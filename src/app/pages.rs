//! Keşif ve detay arayüzü: ana sayfa (türlere göre satırlar), yatay kaydırmalı
//! satırlar, film/dizi detayı (en iyi sürüm, oyuncular, fragman, yorumlar),
//! oyuncu sayfası, Kütüphanem ve yarı saydam üst çubuk.

use super::*;
use crate::downloads::{Item as DlItem, State as DlState};
use egui::scroll_area::{DragScroll, ScrollBarVisibility, ScrollSource};

/// Film/dizi türleri: (Cinemeta adı, Türkçe)
const GENRES: [(&str, &str); 16] = [
    ("Sci-Fi", "Bilim Kurgu"),
    ("Comedy", "Komedi"),
    ("Action", "Aksiyon"),
    ("Thriller", "Gerilim"),
    ("Horror", "Korku"),
    ("Drama", "Dram"),
    ("Crime", "Suç"),
    ("Romance", "Romantik"),
    ("Adventure", "Macera"),
    ("Fantasy", "Fantastik"),
    ("Animation", "Animasyon"),
    ("Mystery", "Gizem"),
    ("Family", "Aile"),
    ("Documentary", "Belgesel"),
    ("History", "Tarih"),
    ("War", "Savaş"),
];

/// Anime türleri: (Kitsu adı, Türkçe)
const ANIME_GENRES: [(&str, &str); 12] = [
    ("Action", "Aksiyon"),
    ("Comedy", "Komedi"),
    ("Romance", "Romantik"),
    ("Fantasy", "Fantastik"),
    ("Sci-Fi", "Bilim Kurgu"),
    ("Drama", "Dram"),
    ("Slice of Life", "Gündelik Hayat"),
    ("Mystery", "Gizem"),
    ("Sports", "Spor"),
    ("Horror", "Korku"),
    ("Psychological", "Psikolojik"),
    ("Adventure", "Macera"),
];

fn genres_for(kind: Kind) -> &'static [(&'static str, &'static str)] {
    if kind == Kind::Anime {
        &ANIME_GENRES
    } else {
        &GENRES
    }
}

/// Uzun animelerde bölümler bu kadarlık parçalar halinde gösterilir.
const EP_CHUNK: u32 = 100;

/// paint_cover ile aynı kırpma (bulanık arka planı hizalamak için).
fn cover_uv(rect: Rect, tex_size: Vec2) -> Rect {
    let ta = tex_size.x / tex_size.y.max(1.0);
    let ra = rect.width() / rect.height().max(1.0);
    if ta > ra {
        let w = ra / ta;
        Rect::from_min_max(Pos2::new((1.0 - w) / 2.0, 0.0), Pos2::new((1.0 + w) / 2.0, 1.0))
    } else {
        let h = ta / ra;
        let top = (1.0 - h) * 0.3;
        Rect::from_min_max(Pos2::new(0.0, top), Pos2::new(1.0, top + h))
    }
}

fn section_title(ui: &mut Ui, title: &str) -> Rect {
    ui.horizontal(|ui| {
        ui.add_space(PAD);
        ui.label(RichText::new(title).font(t::fs(19.0)));
    })
    .response
    .rect
}

fn initials(name: &str) -> String {
    name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase()
}

fn speed_label(b: u64) -> String {
    if b >= 1_000_000 {
        format!("{:.1} MB/s", b as f64 / 1e6)
    } else {
        format!("{:.0} KB/s", b as f64 / 1e3)
    }
}

impl App {
    // ------------------------------------------------------------------ veri

    fn ensure_feed(&mut self, feed: &Feed, ctx: &egui::Context) {
        if !self.rows.contains_key(feed) {
            self.load_more(feed.clone(), ctx);
        }
    }

    /// Satırın bir sonraki sayfasını yükler (ilk çağrıda ilk sayfa).
    pub(super) fn load_more(&mut self, feed: Feed, ctx: &egui::Context) {
        self.req_counter += 1;
        let id = self.req_counter;
        let row = self.rows.entry(feed.clone()).or_default();
        if row.loading || row.end {
            return;
        }
        row.loading = true;
        row.error = None;
        row.req = id;
        let skip = row.items.len();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = catalog::feed(feed.kind, &feed.src, skip);
            let _ = tx.send(Msg::Catalog(feed, id, skip, res));
            ctx.request_repaint();
        });
    }

    pub(super) fn on_catalog(&mut self, feed: Feed, id: u64, skip: usize, res: Result<Vec<Preview>, String>) {
        let Some(row) = self.rows.get_mut(&feed).filter(|r| r.req == id) else { return };
        row.loading = false;
        match res {
            Ok(list) => {
                if skip != row.items.len() {
                    return;
                }
                let before = row.items.len();
                let have: std::collections::HashSet<String> = row.items.iter().map(|p| p.id.clone()).collect();
                row.items.extend(list.into_iter().filter(|p| !have.contains(&p.id)));
                // yeni öğe gelmediyse liste bitti
                if row.items.len() == before || matches!(feed.src, Src::Search(_)) {
                    row.end = true;
                }
            }
            Err(e) => {
                row.error = Some(e);
                row.end = true;
            }
        }
    }

    pub(super) fn search_people(&mut self, q: String, ctx: &egui::Context) {
        self.people.clear();
        if !tmdb::enabled() {
            return;
        }
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = tmdb::search_person(&q);
            let _ = tx.send(Msg::People(q, res));
            ctx.request_repaint();
        });
    }

    pub(super) fn open_person(&mut self, id: u64, ctx: &egui::Context) {
        if !tmdb::enabled() {
            self.toast(ctx, "Oyuncu sayfaları için Ayarlar > Gelişmiş'e TMDB anahtarı gerekli", true);
            return;
        }
        if let Some(d) = self.detail.take() {
            self.detail_stack.push(d);
        }
        self.page = Page::Person(id);
        self.person = Some(PersonState { id, page: None, error: None });
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::PersonLoaded(id, tmdb::person(id)));
            ctx2.request_repaint();
        });
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("scroll_top"), true));
    }

    /// Daha yayınlanmamış bölümün tarihi
    fn yayin_tarihi(&self, m: &Meta, e: &catalog::Episode) -> Option<String> {
        let b = self.takvim.as_ref().filter(|(id, _)| *id == m.preview.id).map(|x| &x.1);
        crate::takvim::cikmadi(e, m.preview.kind == Kind::Anime, b)
    }

    /// Detay sayfası için varsayılan hedef: film ya da kaldığı/ilk bölüm.
    fn default_target(&self, m: &Meta) -> Option<Target> {
        if m.episodes.is_empty() {
            return Some(catalog::movie_target(m));
        }
        let last = self.history.iter().find(|h| h.meta_id == m.preview.id || h.title == m.preview.name);
        let ep = last
            .and_then(|h| {
                let i = m.episodes.iter().position(|e| Some(e.season) == h.season && Some(e.episode) == h.episode)?;
                // bitirdiyse bir sonraki bölüm
                if h.finished() {
                    // sıradaki daha çıkmadıysa son izlenende kalır
                    m.episodes.get(i + 1).filter(|e| self.yayin_tarihi(m, e).is_none()).or(m.episodes.get(i))
                } else {
                    m.episodes.get(i)
                }
            })
            .or_else(|| m.episodes.iter().find(|e| e.season > 0))
            .or(m.episodes.first());
        ep.map(|e| e.target.clone())
    }

    pub(super) fn after_meta(&mut self, id: &str, ctx: &egui::Context) {
        let Some(m) = self.detail.as_ref().filter(|d| d.preview.id == id).and_then(|d| d.meta.clone()) else { return };
        if let Some(tg) = self.default_target(&m) {
            self.find_sources(tg, false, ctx);
        }
        if tmdb::enabled() {
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            let id = id.to_string();
            let tv = m.preview.kind != Kind::Movie;
            let (tmdb_id, imdb) = (m.tmdb_id, m.imdb_id.clone());
            std::thread::spawn(move || {
                let res = (|| {
                    let tid = match tmdb_id {
                        Some(t) => t,
                        None => tmdb::find_imdb(imdb.as_deref().ok_or("IMDb kimliği yok")?, tv)?.ok_or("TMDB'de bulunamadı")?,
                    };
                    tmdb::extras(tid, tv)
                })();
                let _ = tx.send(Msg::Extras(id, res));
                ctx.request_repaint();
            });
        }
    }

    pub(super) fn on_extras(&mut self, id: String, res: Result<tmdb::Extras, String>) {
        let Ok(x) = res else { return };
        let mut learn = None;
        if let Some(d) = self.detail.as_mut().filter(|d| d.preview.id == id) {
            if let Some(title) = x.display_title() {
                learn = Some((d.preview.id.clone(), d.meta.as_ref().map(|m| m.preview.id.clone()), title.clone()));
                if let Some(m) = d.meta.as_mut() {
                    m.preview.name = title.clone();
                }
            }
            d.extras = Some(x);
        }
        if let Some((a, b, title)) = learn {
            self.local.learn_title(&a, &title);
            if let Some(b) = b {
                self.local.learn_title(&b, &title);
            }
        }
    }

    pub(super) fn start_download(&mut self, tg: Target, src: Option<Source>, ctx: &egui::Context) {
        let (meta_id, kind, stype, poster, background, title) = match &self.detail {
            Some(d) => {
                let p = d.meta.as_ref().map(|m| &m.preview).unwrap_or(&d.preview);
                (p.id.clone(), p.kind.key().to_string(), p.stype.clone(), p.poster.clone(), p.background.clone(), p.name.clone())
            }
            None => (String::new(), "movie".into(), "movie".into(), None, None, tg.title.clone()),
        };
        let item = DlItem {
            key: target_key(&tg),
            meta_id,
            kind,
            stype,
            title,
            poster,
            background,
            imdb: tg.imdb.clone(),
            season: tg.season,
            episode: tg.episode,
            kitsu: tg.kitsu.clone(),
            ses_dili: self.secilen_ses().or_else(|| self.detail.as_ref().filter(|d| d.dublaj == Some(true)).map(|_| "tr".into())),
            ..Default::default()
        };
        let c = ctx.clone();
        self.downloads.start(item, src, self.tb(), self.cfg.clone(), move || c.request_repaint());
        self.toast(ctx, format!("İndirme başladı · Masaüstü/Watch Naphian klasörüne iniyor"), false);
    }

    pub(super) fn play_download(&mut self, key: &str, ctx: &egui::Context) {
        let Some(it) = self.downloads.get(key) else { return };
        let Some(path) = it.path.clone().filter(|p| p.exists()) else {
            self.toast(ctx, "Dosya bulunamadı", true);
            return;
        };
        if self.acik_oda().is_some() {
            self.toast(ctx, "İndirilen dosya birlikte izlenemez. Filmin sayfasındaki İzle'yi kullan.", true);
            return;
        }
        let prev = self.history.iter().find(|e| e.key == it.key).cloned();
        let entry = Entry {
            key: it.key.clone(),
            meta_id: it.meta_id.clone(),
            kind: it.kind.clone(),
            stype: it.stype.clone(),
            title: it.title.clone(),
            poster: it.poster.clone(),
            background: it.background.clone(),
            imdb: it.imdb.clone(),
            season: it.season,
            episode: it.episode,
            kitsu: it.kitsu.clone(),
            hash: it.hash.clone(),
            source_title: it.source_title.clone(),
            filename: path.file_name().map(|n| n.to_string_lossy().to_string()),
            position: prev.as_ref().map(|p| p.position).unwrap_or(0.0),
            duration: prev.as_ref().map(|p| p.duration).unwrap_or(0.0),
            ses_dili: it.ses_dili.clone(),
            resmi: None,
            updated: history::now(),
        };
        let start = (self.cfg.resume && !entry.finished() && entry.position > 0.0).then_some(entry.position);
        let (cfg, title, subs) = (self.cfg.clone(), it.label(), it.subs.clone());
        self.oynat(Playback::new(it.label(), "Açılıyor…", Some(entry)), ctx, move |opts, cancel, emit| {
            play::play_local(&cfg, &path, &title, &subs, PlayOptions { start, ses_dili: it.ses_dili.clone(), ..opts }, cancel, emit)
        });
    }

    fn display_name(&self, p: &Preview) -> String {
        self.local.title(&p.id, &p.name).to_string()
    }

    // ------------------------------------------------------------------ üst çubuk

    /// "Güncelleme var" düğmesi: tıklayınca indirir, kurar ve yeniden başlatır.
    pub(super) fn update_pill(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let Some(rel) = self.update.clone() else { return };
        if self.updating {
            ui.label(RichText::new(self.update_msg.clone().unwrap_or_else(|| "Güncelleniyor…".into())).font(t::fm(12.5)).color(t::TEXT_DIM));
            ui.spinner();
            return;
        }
        let label = format!("Güncelleme var · v{}", rel.version);
        let r = t::pill_small(ui, &label, true).on_hover_text(format!(
            "Şu an v{}. Tıklayınca yeni sürüm indirilir ve uygulama yeniden açılır.",
            updater::CURRENT
        ));
        if r.clicked() {
            if rel.asset_url.is_some() {
                acts.push(Action::InstallUpdate);
            } else {
                ui.ctx().open_url(egui::OpenUrl::new_tab(&rel.page));
            }
        }
        if let Some(m) = self.update_msg.clone().filter(|_| !self.updating) {
            ui.label(RichText::new(m).font(t::f(12.0)).color(t::DANGER));
        }
    }

    pub(super) fn nav_overlay(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        let screen = ctx.content_rect();
        let bar = Rect::from_min_size(screen.min, Vec2::new(screen.width(), self.nav_h));
        let under = self.nav_under.clone();
        egui::Area::new(egui::Id::unique("nav-overlay"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .constrain(false)
            .show(ctx, |ui| {
                ui.set_width(screen.width());
                let painter = ui.painter().with_clip_rect(bar);
                let mut over_image = false;
                if let Some((url, img)) = &under {
                    if let Some(tex) = self.texture(&format!("blur:{url}"), (160, 90), ctx) {
                        let inter = bar.intersect(*img);
                        if inter.is_positive() {
                            let uv = cover_uv(*img, tex.resolution_vec2());
                            let fx = |x: f32| uv.min.x + (x - img.min.x) / img.width() * uv.width();
                            let fy = |y: f32| uv.min.y + (y - img.min.y) / img.height() * uv.height();
                            let sub = Rect::from_min_max(Pos2::new(fx(inter.min.x), fy(inter.min.y)), Pos2::new(fx(inter.max.x), fy(inter.max.y)));
                            // görselin alt kısmı sayfada koyulaşarak kayboluyor; arkadaki bulanıklık da öyle solsun
                            let fade = ((img.bottom() - bar.bottom()) / (img.height() * 0.45)).clamp(0.0, 1.0);
                            if fade > 0.02 {
                                let a = (fade * 255.0) as u8;
                                painter.image(tex.id(), inter, sub, Color32::from_rgba_unmultiplied(190, 190, 190, a));
                                over_image = fade > 0.5;
                            }
                        }
                    }
                }
                // ~%75 opak: arkası hafifçe görünür
                painter.rect_filled(bar, CornerRadius::ZERO, t::alpha(t::BG, if over_image { 130 } else { 192 }));
                painter.line_segment(
                    [bar.left_bottom(), bar.right_bottom()],
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, if over_image { 10 } else { 16 })),
                );
                let r = ui.scope(|ui| self.nav(ui, acts)).response;
                self.nav_h = r.rect.height().max(40.0);
            });
    }

    // ------------------------------------------------------------------ kartlar ve satırlar

    pub(super) fn poster_card(&mut self, ui: &mut Ui, p: &Preview, w: f32, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let h = w * 1.5;
        // ekran dışındaki kart yalnız yer kaplar (uzun listelerde her karede yüzlerce kart düzenlenmesin)
        if !ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, Vec2::new(w, h + 52.0))) {
            ui.allocate_space(Vec2::new(w, h + 52.0));
            return;
        }
        let name = self.display_name(p);
        ui.allocate_ui_with_layout(Vec2::new(w, h + 52.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 2.0;
            let (rect, r) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
            if ui.is_rect_visible(rect) {
                let tex = self.poster_tex(p.poster.as_deref(), &ctx);
                ui.painter().rect_filled(rect, CornerRadius::same(10), t::SURFACE_2);
                if let Some(tx) = &tex {
                    t::paint_cover(ui, rect, tx.id(), tx.resolution_vec2(), 10, Color32::WHITE);
                } else {
                    let g = ui.painter().layout(clip(&name, 40), t::fs(14.0), t::TEXT_FAINT, w - 24.0);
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
            let title = ui.add(egui::Label::new(RichText::new(&name).font(t::fs(13.5)).color(t::TEXT)).truncate().sense(Sense::click()));
            // yeni bölüm tarihi varsa yılın yerine o; yılı bilinmeyen liste kartlarında bölüm sayısı
            let yeni = self.yeni_bolumler.iter().find(|y| y.id == p.id).map(|y| (format!("{}. bölüm hazır", y.bolum), true));
            let (alt, one) = yeni
                .or_else(|| crate::takvim::bak(&p.id, p.kind, &ctx)?.kart(p.year.is_none()))
                .unwrap_or_else(|| (year_kind(p), false));
            ui.add(egui::Label::new(RichText::new(alt).font(t::f(12.0)).color(if one { t::READY_FG } else { t::TEXT_FAINT })).truncate());
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() || title.clicked() {
                acts.push(Action::Open(p.clone()));
            }
        });
    }

    /// Ekranda 6 tam + yarım (7.) kart görünecek genişlik.
    fn card_width(avail: f32, min: f32) -> f32 {
        let n = ((avail - PAD) / (min + GAP)).floor().clamp(2.0, 9.0);
        (avail - PAD - GAP * n) / (n + 0.5)
    }

    /// Yatay kaydırılan satır: fareyle basılı tutup sürüklenir, tekerlek/kaydırma ile
    /// kayar, üstüne gelince kenarlarda ok düğmeleri çıkar. Sona yaklaşınca `true` döner.
    fn carousel(&mut self, ui: &mut Ui, id: &str, count: usize, item_w: f32, draw: &mut dyn FnMut(&mut App, &mut Ui, usize)) -> bool {
        let ctx = ui.ctx().clone();
        let off_id = egui::Id::unique(("car-off", id));
        let cur: f32 = ctx.data(|d| d.get_temp(off_id)).unwrap_or(0.0);
        let mut sa = egui::ScrollArea::horizontal()
            .id_salt(("car", id))
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .scroll_source(ScrollSource { scroll_bar: false, drag: DragScroll::Always, mouse_wheel: true })
            .on_drag_cursor(egui::CursorIcon::Grabbing);
        // ok düğmesiyle istenen kaydırmayı yumuşakça uygula
        if let Some(target) = self.scroll_req.get(id).copied() {
            let next = cur + (target - cur) * 0.28;
            if (target - next).abs() < 1.0 {
                self.scroll_req.remove(id);
                sa = sa.horizontal_scroll_offset(target);
            } else {
                sa = sa.horizontal_scroll_offset(next);
                ctx.request_repaint();
            }
        }
        let out = ui
            .scope(|ui| {
                // dikey tekerlek sayfayı kaydırsın, satırı değil
                ui.style_mut().always_scroll_the_only_direction = false;
                sa.show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        ui.add_space(PAD);
                        for i in 0..count {
                            draw(self, ui, i);
                        }
                        ui.add_space(PAD);
                    });
                })
            })
            .inner;
        // inner_rect yüksekliği güvenilmez (dikey kaydırma içinde kırpılıyor); içerik boyunu kullan
        let view = Rect::from_min_size(out.inner_rect.min, Vec2::new(out.inner_rect.width(), out.content_size.y));
        let offset = out.state.clamped_offset().x;
        let max = (out.content_size.x - view.width()).max(0.0);
        ctx.data_mut(|d| d.insert_temp(off_id, offset));
        if ui.rect_contains_pointer(view) && max > 0.0 {
            let step = (view.width() - PAD * 2.0).max(item_w);
            for (left, show) in [(true, offset > 2.0), (false, offset < max - 2.0)] {
                if !show {
                    continue;
                }
                let cx = if left { view.left() + 26.0 } else { view.right() - 26.0 };
                let c = Pos2::new(cx, view.top() + item_w * 0.75);
                let rr = Rect::from_center_size(c, Vec2::splat(40.0));
                let resp = ui.interact(rr, egui::Id::unique(("car-arrow", id, left)), Sense::click());
                let fill = if resp.hovered() { Color32::from_rgba_unmultiplied(255, 255, 255, 235) } else { Color32::from_rgba_unmultiplied(20, 20, 24, 210) };
                let fg = if resp.hovered() { t::BG } else { t::TEXT };
                ui.painter().circle(c, 20.0, fill, Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 40)));
                let s = 5.0;
                let pts = if left {
                    [c + Vec2::new(s * 0.5, -s * 1.3), c + Vec2::new(-s * 0.7, 0.0), c + Vec2::new(s * 0.5, s * 1.3)]
                } else {
                    [c + Vec2::new(-s * 0.5, -s * 1.3), c + Vec2::new(s * 0.7, 0.0), c + Vec2::new(-s * 0.5, s * 1.3)]
                };
                ui.painter().line(pts.to_vec(), Stroke::new(2.2, fg));
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    let base = self.scroll_req.get(id).copied().unwrap_or(offset);
                    let target = if left { (base - step).max(0.0) } else { (base + step).min(max) };
                    self.scroll_req.insert(id.to_string(), target);
                    ctx.request_repaint();
                }
            }
        }
        offset + view.width() > out.content_size.x - item_w * 4.0
    }

    /// Bir katalog satırı. Görünür olunca yüklenir, kaydırdıkça devamı gelir.
    fn poster_row(&mut self, ui: &mut Ui, feed: Feed, title: &str, more: Option<Action>, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let header = ui
            .horizontal(|ui| {
                ui.add_space(PAD);
                ui.label(RichText::new(title).font(t::fs(19.0)));
                if let Some(a) = more {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(PAD);
                        let r = ui.add(egui::Label::new(RichText::new("Tümünü gör  ›").font(t::fm(13.0)).color(t::TEXT_DIM)).sense(Sense::click()));
                        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            acts.push(a);
                        }
                    });
                }
            })
            .response
            .rect;
        // ekranın biraz altındaysa da yükle (kaydırırken boş görünmesin)
        if ui.is_rect_visible(header.expand2(Vec2::new(0.0, 700.0))) {
            self.ensure_feed(&feed, &ctx);
        }
        let (items, loading, error, end) = match self.rows.get(&feed) {
            Some(r) => (r.items.clone(), r.loading, r.error.clone(), r.end),
            None => (vec![], true, None, false),
        };
        ui.add_space(4.0);
        if let Some(e) = error.filter(|_| items.is_empty()) {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.label(RichText::new(clip(&e, 140)).color(t::DANGER).font(t::f(12.5)));
            });
        }
        let w = Self::card_width(ui.available_width(), 168.0);
        let skeleton = if items.is_empty() && loading { 8 } else if loading { 2 } else { 0 };
        let id = format!("{:?}", feed);
        let n = items.len();
        let near_end = self.carousel(ui, &id, n + skeleton, w, &mut |app, ui, i| {
            if i < n {
                app.poster_card(ui, &items[i], w, acts);
            } else {
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, w * 1.5), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(10), t::SURFACE);
            }
        });
        if near_end && !loading && !end && n > 0 {
            acts.push(Action::LoadMore(feed));
        }
        ui.add_space(18.0);
    }

    /// Izgara; en alta gelince devamı yüklenir.
    fn poster_grid(&mut self, ui: &mut Ui, feed: &Feed, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        self.ensure_feed(feed, &ctx);
        let (items, loading, error, end) = match self.rows.get(feed) {
            Some(r) => (r.items.clone(), r.loading, r.error.clone(), r.end),
            None => (vec![], true, None, false),
        };
        let avail = ui.available_width() - PAD * 2.0;
        let n = ((avail + GAP) / (176.0 + GAP)).floor().max(2.0);
        let w = (avail - GAP * (n - 1.0)) / n;
        let satir_h = w * 1.5 + 52.0;
        for row in items.chunks(n as usize) {
            // görünmeyen satır yalnız yer kaplar
            if !ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, Vec2::new(avail, satir_h))) {
                ui.allocate_space(Vec2::new(ui.available_width(), satir_h));
                ui.add_space(14.0);
                continue;
            }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                ui.add_space(PAD);
                for p in row {
                    self.poster_card(ui, p, w, acts);
                }
            });
            ui.add_space(14.0);
        }
        let (sentinel, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::hover());
        if loading {
            ui.painter().text(sentinel.center(), egui::Align2::CENTER_CENTER, "Yükleniyor…", t::f(13.0), t::TEXT_FAINT);
        } else if let Some(e) = error {
            ui.painter().text(sentinel.center(), egui::Align2::CENTER_CENTER, clip(&e, 120), t::f(12.5), t::DANGER);
        } else if !end && ui.is_rect_visible(sentinel.expand(600.0)) {
            acts.push(Action::LoadMore(feed.clone()));
        }
    }

    // ------------------------------------------------------------------ ana sayfa

    fn hero(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let movies = self.rows.get(&Feed::new(Kind::Movie, Src::Top)).map(|r| r.items.clone()).unwrap_or_default();
        let series = self.rows.get(&Feed::new(Kind::Series, Src::Top)).map(|r| r.items.clone()).unwrap_or_default();
        let mut candidates: Vec<Preview> = Vec::new();
        for i in 0..4 {
            for list in [&movies, &series] {
                if let Some(p) = list.iter().filter(|p| p.background.is_some()).nth(i) {
                    candidates.push(p.clone());
                }
            }
        }
        let w = ui.available_width();
        let h = (w * 0.44).clamp(440.0, 660.0);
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
        if let Some(bg) = p.background.clone() {
            self.nav_under = Some((bg, rect));
        }

        if let Some(tx) = self.backdrop_tex(p.background.as_deref(), &ctx) {
            t::paint_cover(ui, rect, tx.id(), tx.resolution_vec2(), 0, Color32::WHITE);
        }
        t::hgradient(ui, Rect::from_min_max(rect.min, Pos2::new(rect.left() + w * 0.65, rect.bottom())), t::alpha(t::BG, 235), t::alpha(t::BG, 0));
        t::vgradient(ui, Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - h * 0.55), rect.max), t::alpha(t::BG, 0), t::BG);

        let content = Rect::from_min_max(
            Pos2::new(rect.left() + PAD, rect.top() + self.nav_h + 24.0),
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
        cui.add(egui::Label::new(RichText::new(self.display_name(&p)).font(t::fd(54.0)).color(t::TEXT)).wrap());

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

    fn continue_card(&mut self, ui: &mut Ui, e: &Entry, w: f32, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let h = w * 9.0 / 16.0;
        let (rect, r) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
        if ui.is_rect_visible(rect) {
            ui.painter().rect_filled(rect, CornerRadius::same(12), t::SURFACE_2);
            let img = e.background.clone().or(e.poster.clone());
            if let Some(tx) = self.backdrop_tex(img.as_deref(), &ctx) {
                t::paint_cover(ui, rect, tx.id(), tx.resolution_vec2(), 12, Color32::WHITE);
            }
            let shade = Rect::from_min_max(Pos2::new(rect.left(), rect.top() + h * 0.35), rect.max);
            t::vgradient(ui, shade, Color32::TRANSPARENT, Color32::from_rgba_unmultiplied(0, 0, 0, 225));
            let title = self.local.title(&e.meta_id, &e.title).to_string();
            let tg = ui.painter().layout(clip(&title, 34), t::fs(15.0), t::TEXT, w - 28.0);
            let sub = ui.painter().layout_no_wrap(e.remaining_label(), t::f(12.0), t::TEXT_DIM);
            let base = rect.left_bottom() + Vec2::new(14.0, -20.0);
            ui.painter().galley(base - Vec2::new(0.0, sub.size().y + tg.size().y + 4.0), tg, t::TEXT);
            ui.painter().galley(base - Vec2::new(0.0, sub.size().y), sub, t::TEXT_DIM);
            t::progress_bar(ui, Rect::from_min_size(rect.left_bottom() + Vec2::new(14.0, -12.0), Vec2::new(w - 28.0, 3.0)), e.progress());
            if r.hovered() {
                hover_ring(ui, rect, 12, false);
                play_icon(ui, rect.center(), 24.0);
            }
        }
        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.clicked() {
            acts.push(Action::Resume(e.clone()));
        }
        r.context_menu(|ui| {
            if ui.button("Detaya git").clicked() {
                acts.push(Action::OpenEntry(e.clone()));
                ui.close();
            }
            if ui.button("Listeden kaldır").clicked() {
                acts.push(Action::Forget(e.key.clone()));
                ui.close();
            }
        });
    }

    fn continue_row(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let mut items = history::devam(&self.history);
        items.truncate(30);
        if items.is_empty() {
            return;
        }
        section_title(ui, "Kaldığın yerden devam et");
        ui.add_space(4.0);
        let w = Self::card_width(ui.available_width(), 290.0);
        let n = items.len();
        self.carousel(ui, "continue", n, w * 0.6, &mut |app, ui, i| app.continue_card(ui, &items[i], w, acts));
        ui.add_space(22.0);
    }

    /// Takip edilen dizilerin çıkıp hazırlanmış bölümleri
    fn yeni_bolum_satiri(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let mut gorulen = std::collections::HashSet::new();
        let l: Vec<Preview> = self
            .yeni_bolumler
            .iter()
            .filter(|y| gorulen.insert(y.id.clone()))
            .map(|y| Preview {
                id: y.id.clone(),
                kind: Kind::from_key(&y.kind),
                stype: if y.kind == "anime" { "anime" } else { "series" }.into(),
                name: y.ad.clone(),
                poster: y.poster.clone(),
                year: None,
                background: None,
                rating: None,
                description: None,
                genres: vec![],
            })
            .collect();
        if l.is_empty() {
            return;
        }
        section_title(ui, "Yeni bölümler hazır");
        ui.add_space(4.0);
        let w = Self::card_width(ui.available_width(), 170.0);
        self.carousel(ui, "yeni-bolum", l.len(), w, &mut |app, ui, i| app.poster_card(ui, &l[i], w, acts));
        ui.add_space(22.0);
    }

    pub(super) fn home(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        self.ensure_feed(&Feed::new(Kind::Movie, Src::Top), &ctx);
        self.ensure_feed(&Feed::new(Kind::Series, Src::Top), &ctx);
        self.hero(ui, acts);
        ui.add_space(6.0);
        self.yeni_bolum_satiri(ui, acts);
        self.continue_row(ui, acts);
        self.personal_rows(ui, acts);
        let more = |k: Kind| Some(Action::Nav(Page::Browse(k)));
        self.poster_row(ui, Feed::new(Kind::Movie, Src::Top), "Çok izlenen filmler", more(Kind::Movie), acts);
        self.poster_row(ui, Feed::new(Kind::Series, Src::Top), "Çok izlenen diziler", more(Kind::Series), acts);
        // resmî YouTube kanallarından; oturum yoksa ya da liste alınamadıysa boş satır görünmez
        for (k, src, ad) in [
            (Kind::Series, Src::Dublaj, "Türkçe dublajlı diziler ve çizgi filmler"),
            (Kind::Series, Src::DublajAsya, "Türkçe dublajlı Hint ve Asya dizileri"),
            (Kind::Movie, Src::Dublaj, "Türkçe dublajlı filmler"),
        ] {
            let f = Feed::new(k, src);
            self.ensure_feed(&f, &ctx);
            if self.rows.get(&f).is_some_and(|r| !r.items.is_empty()) {
                self.poster_row(ui, f, ad, None, acts);
            }
        }
        if tmdb::enabled() {
            self.poster_row(ui, Feed::new(Kind::Series, Src::Lang("tr".into())), "Türk dizileri", None, acts);
        }
        self.poster_row(ui, Feed::new(Kind::Anime, Src::Trending), "Şu an trend animeler", more(Kind::Anime), acts);
        if tmdb::enabled() {
            self.poster_row(ui, Feed::new(Kind::Movie, Src::Lang("tr".into())), "Türk filmleri", None, acts);
        }

        // Türlere göre öneriler; en çok izlediğin türler üstte
        let mut rows: Vec<(Kind, &str, String, u32, usize)> = Vec::new();
        let plan: [(Kind, &str); 14] = [
            (Kind::Movie, "Sci-Fi"),
            (Kind::Movie, "Comedy"),
            (Kind::Movie, "Action"),
            (Kind::Series, "Crime"),
            (Kind::Movie, "Thriller"),
            (Kind::Series, "Comedy"),
            (Kind::Anime, "Action"),
            (Kind::Movie, "Horror"),
            (Kind::Series, "Drama"),
            (Kind::Movie, "Romance"),
            (Kind::Anime, "Romance"),
            (Kind::Movie, "Animation"),
            (Kind::Series, "Sci-Fi"),
            (Kind::Movie, "Documentary"),
        ];
        for (i, (k, g)) in plan.iter().enumerate() {
            let tr = genres_for(*k).iter().find(|(e, _)| e == g).map(|(_, t)| *t).unwrap_or(g);
            let suffix = match k {
                Kind::Movie => "filmleri",
                Kind::Series => "dizileri",
                Kind::Anime => "animeleri",
            };
            rows.push((*k, g, format!("{tr} {suffix}"), self.local.taste_of(g), i));
        }
        rows.sort_by_key(|r| (std::cmp::Reverse(r.3), r.4));
        for (k, g, title, _, _) in rows {
            self.poster_row(ui, Feed::new(k, Src::Genre(g.to_string())), &title, Some(Action::Nav(Page::Browse(k))), acts);
        }
        ui.add_space(30.0);
    }

    pub(super) fn browse(&mut self, ui: &mut Ui, kind: Kind, acts: &mut Vec<Action>) {
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new(kind.label()).font(t::fd(34.0)));
        });
        ui.add_space(12.0);
        let sel = self.browse_genre.clone();
        ui.horizontal_wrapped(|ui| {
            ui.add_space(PAD);
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            if t::chip(ui, "Çok izlenen", None, sel.is_none()).clicked() {
                acts.push(Action::BrowseGenre(None));
            }
            if kind != Kind::Anime && tmdb::enabled() && t::chip(ui, "Türk yapımları", None, sel.as_deref() == Some("lang:tr")).clicked() {
                acts.push(Action::BrowseGenre(Some("lang:tr".into())));
            }
            if kind != Kind::Anime && t::chip(ui, "Türkçe dublajlı", None, sel.as_deref() == Some("dublaj")).clicked() {
                acts.push(Action::BrowseGenre(Some("dublaj".into())));
            }
            if kind == Kind::Series && t::chip(ui, "Hint ve Asya (dublajlı)", None, sel.as_deref() == Some("dublaj-asya")).clicked() {
                acts.push(Action::BrowseGenre(Some("dublaj-asya".into())));
            }
            for (g, tr) in genres_for(kind) {
                if t::chip(ui, tr, None, sel.as_deref() == Some(*g)).clicked() {
                    acts.push(Action::BrowseGenre(Some(g.to_string())));
                }
            }
        });
        ui.add_space(16.0);
        let src = match sel.as_deref() {
            None => Src::Top,
            Some("lang:tr") => Src::Lang("tr".into()),
            Some("dublaj") if kind != Kind::Anime => Src::Dublaj,
            Some("dublaj-asya") if kind == Kind::Series => Src::DublajAsya,
            Some(g) if genres_for(kind).iter().any(|(e, _)| *e == g) => Src::Genre(g.to_string()),
            Some(_) => Src::Top,
        };
        self.poster_grid(ui, &Feed::new(kind, src), acts);
        ui.add_space(30.0);
    }

    fn person_circle(&mut self, ui: &mut Ui, name: &str, sub: &str, photo: Option<&str>, w: f32) -> egui::Response {
        let ctx = ui.ctx().clone();
        ui.allocate_ui_with_layout(Vec2::new(w, w + 46.0), Layout::top_down(Align::Center), |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 2.0;
            let (rect, r) = ui.allocate_exact_size(Vec2::splat(w), Sense::click());
            if ui.is_rect_visible(rect) {
                ui.painter().circle_filled(rect.center(), w / 2.0, t::SURFACE_2);
                match photo.and_then(|u| self.texture(u, (300, 450), &ctx)) {
                    Some(tx) => t::paint_cover(ui, rect, tx.id(), tx.resolution_vec2(), (w / 2.0) as u8, Color32::WHITE),
                    None => {
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, initials(name), t::fd(w * 0.28), t::TEXT_FAINT);
                    }
                }
                if r.hovered() {
                    ui.painter().circle_stroke(rect.center(), w / 2.0 - 0.75, Stroke::new(1.5, t::TEXT));
                }
            }
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(name).font(t::fs(13.0))).truncate());
            if !sub.is_empty() {
                ui.add(egui::Label::new(RichText::new(sub).font(t::f(11.5)).color(t::TEXT_FAINT)).truncate());
            }
            r
        })
        .inner
    }

    pub(super) fn search(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let q = self.query.trim().to_string();
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new(format!("“{q}”")).font(t::fd(30.0)));
        });
        ui.add_space(10.0);
        if !self.people.is_empty() {
            section_title(ui, "Oyuncular");
            ui.add_space(4.0);
            let people = self.people.clone();
            let n = people.len();
            self.carousel(ui, "people", n, 120.0, &mut |app, ui, i| {
                let p = &people[i];
                if app.person_circle(ui, &p.name, &p.known_for, p.photo.as_deref(), 120.0).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    acts.push(Action::OpenPerson(p.id));
                }
            });
            ui.add_space(18.0);
        }
        let mut any = !self.people.is_empty();
        for k in [Kind::Movie, Kind::Series, Kind::Anime] {
            let feed = Feed::new(k, Src::Search(q.clone()));
            let empty = self.rows.get(&feed).map(|r| !r.loading && r.items.is_empty()).unwrap_or(false);
            if empty {
                continue;
            }
            any = true;
            self.poster_row(ui, feed, k.label(), None, acts);
        }
        if !any {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.label(RichText::new("Sonuç bulunamadı.").color(t::TEXT_DIM));
            });
        }
    }

    // ------------------------------------------------------------------ detay

    pub(super) fn detail_view(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let Some(d) = self.detail.as_ref() else { return };
        let preview = d.meta.as_ref().map(|m| m.preview.clone()).unwrap_or_else(|| d.preview.clone());
        let meta = d.meta.clone();
        let extras = d.extras.clone();
        let loading = d.loading;
        let error = d.error.clone();
        let name = extras.as_ref().and_then(|x| x.display_title()).unwrap_or_else(|| self.display_name(&d.preview).to_string());
        let name = if name.is_empty() { preview.name.clone() } else { name };
        let takvim = crate::takvim::bak(&preview.id, preview.kind, &ctx);
        let gelecek = takvim.as_ref().and_then(|b| b.gelecek());
        // daha hiç bölümü çıkmamış: İzle yerine tarih yazar
        let baslamadi = takvim.as_ref().is_some_and(|b| b.baslamadi());
        self.takvim = takvim.map(|b| (preview.id.clone(), b));

        let w = ui.available_width();
        let hero_h = (w * 0.42).clamp(500.0, 640.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, hero_h), Sense::hover());
        if let Some(bg) = preview.background.clone() {
            self.nav_under = Some((bg, rect));
        }
        if let Some(tx) = self.backdrop_tex(preview.background.as_deref(), &ctx) {
            t::paint_cover(ui, rect, tx.id(), tx.resolution_vec2(), 0, Color32::from_gray(170));
        }
        t::hgradient(ui, Rect::from_min_max(rect.min, Pos2::new(rect.left() + w * 0.8, rect.bottom())), t::alpha(t::BG, 245), t::alpha(t::BG, 30));
        t::vgradient(ui, Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - hero_h * 0.5), rect.max), t::alpha(t::BG, 0), t::BG);

        let inner = Rect::from_min_max(rect.min + Vec2::new(PAD, self.nav_h), rect.max - Vec2::new(PAD, 0.0));
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
        cui.add_space(14.0);
        let back = cui.add(egui::Label::new(RichText::new("‹  Geri dön").font(t::fm(13.0)).color(t::TEXT_DIM)).sense(Sense::click()));
        if back.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            acts.push(Action::Back);
        }
        cui.add_space(16.0);
        cui.horizontal_top(|ui| {
            let pw = 220.0;
            let (pr, _) = ui.allocate_exact_size(Vec2::new(pw, pw * 1.5), Sense::hover());
            ui.painter().rect_filled(pr, CornerRadius::same(14), t::SURFACE_2);
            if let Some(tx) = self.poster_tex(preview.poster.as_deref(), &ctx) {
                t::paint_cover(ui, pr, tx.id(), tx.resolution_vec2(), 14, Color32::WHITE);
            }
            ui.painter().rect_stroke(pr, CornerRadius::same(14), Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 22)), egui::StrokeKind::Inside);
            ui.add_space(30.0);
            ui.vertical(|ui| {
                ui.set_max_width((w - pw - PAD * 2.0 - 40.0).min(760.0));
                let mut top = vec![];
                if let Some(y) = &preview.year {
                    top.push(y.trim_end_matches(['–', '-']).to_string());
                }
                top.push(match preview.kind {
                    Kind::Movie => "Film".to_string(),
                    Kind::Series => "Dizi".to_string(),
                    Kind::Anime => "Anime".to_string(),
                });
                if let Some(rt) = meta.as_ref().and_then(|m| m.runtime.clone()) {
                    top.push(rt);
                }
                if let Some(c) = meta.as_ref().and_then(|m| m.country.clone()) {
                    top.push(c.split(',').next().unwrap_or(&c).trim().to_string());
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.label(RichText::new(top.join("  ·  ")).font(t::fm(13.0)).color(t::TEXT_DIM));
                    if let Some(g) = &gelecek {
                        ui.label(RichText::new(format!("  ·  {g}")).font(t::fm(13.0)).color(t::READY_FG));
                    }
                });
                // Yapımın logosu varsa büyük başlık yerine logo
                let logo = meta.as_ref().and_then(|m| m.logo.clone()).and_then(|u| self.texture(&u, (800, 310), &ctx));
                match logo {
                    Some(tx) => {
                        let sz = tx.resolution_vec2();
                        let scale = (380.0 / sz.x).min(130.0 / sz.y.max(1.0));
                        ui.add_space(6.0);
                        ui.add(egui::Image::new((tx.id(), sz * scale))).on_hover_text(&name);
                        ui.add_space(4.0);
                        ui.label(RichText::new(&name).font(t::fs(16.0)).color(t::TEXT));
                    }
                    None => {
                        ui.add(egui::Label::new(RichText::new(&name).font(t::fd(46.0))).wrap());
                    }
                }
                if name != preview.name && !preview.name.is_empty() {
                    ui.label(RichText::new(&preview.name).font(t::f(13.5)).color(t::TEXT_FAINT));
                }
                if !preview.genres.is_empty() {
                    ui.label(RichText::new(preview.genres.join("  ·  ")).font(t::f(13.5)).color(t::TEXT_DIM));
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let score = |ui: &mut Ui, label: &str, v: String| {
                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 16))
                            .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 24)))
                            .corner_radius(10.0)
                            .inner_margin(egui::Margin::symmetric(12, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(label).font(t::fs(11.0)).color(t::TEXT_FAINT));
                                    ui.label(RichText::new(v).font(t::fd(19.0)).color(t::TEXT));
                                });
                            });
                    };
                    if let Some(r) = &preview.rating {
                        score(ui, "IMDb", r.clone());
                    }
                    if let Some(v) = extras.as_ref().and_then(|x| x.vote) {
                        score(ui, "TMDB", format!("{v:.1}"));
                    }
                });
                ui.add_space(6.0);
                let desc = extras.as_ref().and_then(|x| x.overview_tr.clone()).or(preview.description.clone());
                if let Some(desc) = desc {
                    ui.add(egui::Label::new(RichText::new(clip(&desc, 460)).font(t::f(14.5)).color(t::TEXT_DIM)).wrap());
                }
                ui.add_space(14.0);
                if loading {
                    ui.spinner();
                }
                if let Some(e) = &error {
                    ui.label(RichText::new(e).color(t::DANGER));
                }
                if baslamadi {
                    t::pill(ui, gelecek.as_deref().unwrap_or("Daha yayınlanmadı"), false);
                } else if meta.is_some() {
                    self.watch_panel(ui, &extras, &meta, acts);
                }
                ui.add_space(8.0);
                let pv = preview.clone();
                self.with_social(|s, app| s.detail_section(ui, &pv, app));
            });
        });
        // Alt arayüz sayfada yer ayırmaz: içerik kapaktan uzunsa taşan kadar yer açılır,
        // yoksa bölümler düğmelerin üstüne biner
        let tasan = cui.min_rect().bottom() + 12.0 - rect.bottom();
        if tasan > 0.0 {
            ui.add_space(tasan);
        }

        if let Some(m) = &meta {
            if !m.episodes.is_empty() || baslamadi {
                ui.add_space(8.0);
                self.episodes(ui, m, acts);
            } else if let Some(l) = self.detail.as_ref().filter(|d| d.resmi_acik && d.resmi.len() > 1).map(|d| d.resmi.clone()) {
                self.resmi_izgara(ui, "Türkçe videolar", &l, &m.preview.name, acts);
            }
            let cast = extras.as_ref().map(|x| x.cast.clone()).filter(|c| !c.is_empty()).unwrap_or_else(|| m.cast.clone());
            if !cast.is_empty() {
                ui.add_space(10.0);
                section_title(ui, "Oyuncular");
                ui.add_space(4.0);
                let n = cast.len();
                self.carousel(ui, "cast", n, 112.0, &mut |app, ui, i| {
                    let c = &cast[i];
                    let r = app.person_circle(ui, &c.name, &c.character, c.photo.as_deref(), 112.0);
                    if let Some(id) = c.tmdb_id {
                        if r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Oynadığı yapımlar").clicked() {
                            acts.push(Action::OpenPerson(id));
                        }
                    }
                });
                ui.add_space(14.0);
            }
        }
        if let Some(x) = &extras {
            if !x.reviews.is_empty() {
                self.reviews(ui, &x.reviews);
            }
        }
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

    /// İzle / Fragman / İndir düğmeleri ve otomatik seçilen en iyi sürüm.
    fn watch_panel(&mut self, ui: &mut Ui, extras: &Option<tmdb::Extras>, meta: &Option<Meta>, acts: &mut Vec<Action>) {
        let Some(d) = self.detail.as_ref() else { return };
        let Some(m) = meta else { return };
        let target = d.target.clone().or_else(|| self.default_target(m));
        let Some(target) = target else { return };
        let loading = d.sources_loading;
        let yt = d.yt.clone();
        let yt_loading = d.yt_loading;
        let turkish = self.detail_turkish();
        let sources = self.usable_sources();
        let (alt_open, secili) = (d.alt_open, d.kalite.clone());
        let (dublaj_var, dublaj) = (self.dublaj_var(), self.dublaj_secili());
        let warnings = d.warnings.clone();
        let (resmi, resmi_acik) = (d.resmi.clone(), d.resmi_acik);
        let best = self.en_iyi_kaynak(&sources);
        // resmî YouTube yayını varsa o açılır, kopya hazırlanmaz
        if !loading && !yt_loading && yt.is_empty() {
            self.onceden_hazirla(&target, &sources, best.as_ref(), ui.ctx());
            if let Some(s) = &best {
                self.siraya_koy(&target, s);
            }
        }
        let kaliteler = self.kaliteler(&sources);
        let ep_label = match (target.season, target.episode, &target.kitsu) {
            (_, _, Some((_, e))) if !m.episodes.is_empty() => format!(" · {e}. bölüm"),
            (Some(s), Some(e), _) => format!(" · S{s} B{e}"),
            _ => String::new(),
        };
        let dl = self.downloads.get(&target_key(&target));
        let trailer = extras.as_ref().and_then(|x| x.trailer.clone()).or(m.trailer.clone());

        ui.horizontal(|ui| {
            let label = format!("▶  İzle{ep_label}");
            if t::pill(ui, &label, true).clicked() {
                match (&best, yt.first()) {
                    // Türk yapımında önce resmî yayın
                    (_, Some(v)) => acts.push(Action::WatchYoutube(target.clone(), v.clone())),
                    (Some(s), _) if !yt_loading => acts.push(Action::Watch(target.clone(), s.clone())),
                    _ => acts.push(Action::FindSources(target.clone(), true)),
                }
            }
            self.birlikte_dugmesi(ui, acts, false);
            if let Some(k) = &trailer {
                if t::pill(ui, "Fragman", false).on_hover_text("YouTube'da açılır").clicked() {
                    acts.push(Action::Trailer(k.clone()));
                }
            }
            match &dl {
                Some(it) if it.active() => {
                    let pct = (it.progress() * 100.0).round();
                    if t::pill(ui, &format!("İniyor %{pct:.0}"), false).on_hover_text("Kütüphanem > İndirilenler").clicked() {
                        acts.push(Action::Nav(Page::Library));
                        acts.push(Action::LibTab(LibTab::Downloads));
                    }
                }
                Some(it) if it.state == DlState::Done => {
                    if t::pill(ui, "İndirildi · Oynat", false).clicked() {
                        acts.push(Action::PlayDownload(it.key.clone()));
                    }
                }
                _ => {
                    if t::pill(ui, "İndir", false).on_hover_text("Masaüstü/Watch Naphian klasörüne iner").clicked() {
                        acts.push(Action::Download(target.clone(), best.clone()));
                    }
                }
            }
        });
        ui.add_space(10.0);
        if self.acik_oda().is_some() {
            self.birlikte_satiri(ui, acts);
            ui.add_space(8.0);
        }

        // Yabancı yapım: altyazılı mı dublajlı mı. Dublajlı kopya yoksa tek seçenek altyazılı.
        if !turkish {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let mut v = dublaj as usize;
                if dublaj_var {
                    if t::segmented(ui, &mut v, &["Altyazılı", "Dublaj"]) {
                        acts.push(Action::Dublaj(v == 1));
                    }
                } else {
                    t::segmented(ui, &mut v, &["Altyazılı"]);
                    let not = if loading { "Türkçe dublaj aranıyor…" } else { "Türkçe dublajı yok" };
                    if resmi.is_empty() && (loading || best.is_some()) {
                        ui.label(RichText::new(not).font(t::f(12.5)).color(t::TEXT_FAINT));
                    }
                }
                // hak sahibinin Türkçe YouTube kanalındaki bölümler
                resmi_dugme(ui, &resmi, resmi_acik, &m.preview.name, acts);
            });
            if let Some(l) = extras.as_ref().map(|x| &x.nerede).filter(|l| !l.is_empty()) {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("Türkiye'de: {}", l.join(", "))).font(t::f(12.5)).color(t::TEXT_DIM)).on_hover_text("Kaynak: JustWatch");
            }
            ui.add_space(8.0);
        } else if !resmi.is_empty() {
            ui.horizontal(|ui| resmi_dugme(ui, &resmi, resmi_acik, &m.preview.name, acts));
            ui.add_space(8.0);
        }

        if let Some(s) = best.as_ref().filter(|_| crate::config::DENEME && yt.is_empty()) {
            ui.label(RichText::new(format!("TEST · {}", crate::hazirlik::durum(&target, &s.hash))).font(t::f(12.5)).color(t::TEXT_DIM));
            ui.add_space(4.0);
        }

        // En iyi sürüm kartı: boyut yok, sadece ne izleneceği
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(v) = yt.first() {
                ui.label(RichText::new("Oynatılacak").font(t::f(12.5)).color(t::TEXT_FAINT));
                t::badge(ui, "YouTube", BadgeKind::Strong);
                t::badge(ui, "Resmî yayın", BadgeKind::Plain);
                ui.label(RichText::new(clip(&v.channel, 40)).font(t::f(12.5)).color(t::TEXT_DIM));
                if let Some(s) = &best {
                    ui.add_space(6.0);
                    let r = ui.add(egui::Label::new(RichText::new("Başka kopyadan izle").font(t::fm(12.5)).color(t::TEXT_DIM).underline()).sense(Sense::click()));
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        acts.push(Action::Watch(target.clone(), s.clone()));
                    }
                }
                return;
            }
            if loading && best.is_none() {
                ui.spinner();
                ui.label(RichText::new("En iyi sürüm seçiliyor…").font(t::f(13.0)).color(t::TEXT_DIM));
                return;
            }
            match &best {
                Some(s) => {
                    ui.label(RichText::new("Oynatılacak").font(t::f(12.5)).color(t::TEXT_FAINT));
                    // dublaj düşük kalitedeyse görüntü daha iyi kopyadan gelir: gerçekte oynayacak olan yazılır
                    use crate::hazirlik::Asama;
                    let durum = if dublaj { crate::hazirlik::birlesik_durum(&target, &s.hash) } else { None };
                    if dublaj && !durum.as_ref().is_some_and(|b| b.1 == Asama::Hazir) {
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
                    }
                    let olmadi = durum.clone().filter(|b| b.1 == Asama::Olmadi && secili.is_some()).map(|b| b.0);
                    let birlesik = durum.filter(|b| b.1 != Asama::Olmadi).map(|(k, a)| (k, a == Asama::Hazir));
                    match &birlesik {
                        Some((k, true)) => {
                            t::badge(ui, k, BadgeKind::Strong);
                            t::badge(ui, "Türkçe ses", BadgeKind::Plain);
                        }
                        Some((k, false)) => {
                            ui.spinner();
                            ui.label(RichText::new(format!("{k} görüntü hazırlanıyor…")).font(t::f(12.5)).color(t::TEXT_DIM));
                        }
                        None => {}
                    }
                    let mut shown = 0;
                    for tag in s.tags.iter().filter(|_| birlesik.is_none()) {
                        let kind = match *tag {
                            "4K" => BadgeKind::Strong,
                            "HEVC" | "AV1" | "CAM" | "Atmos" | "HD Ses" => continue,
                            _ => BadgeKind::Plain,
                        };
                        t::badge(ui, tag, kind);
                        shown += 1;
                        if shown >= 5 {
                            break;
                        }
                    }
                    let audio = audio_label(&s.title);
                    if audio != "Belirtilmemiş" && birlesik.is_none() {
                        t::badge(ui, &audio, BadgeKind::Plain);
                    }
                    if s.cached && birlesik.as_ref().is_none_or(|b| b.1) {
                        // elle seçilen kalitenin hazırlandığı görünsün
                        if secili.is_some() && !crate::hazirlik::bitti(&target, &s.hash) {
                            ui.spinner();
                            ui.label(RichText::new("hazırlanıyor…").font(t::f(12.5)).color(t::TEXT_DIM));
                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
                        } else {
                            t::badge(ui, "Hemen açılır", BadgeKind::Ready);
                        }
                    }
                    if let Some(k) = olmadi {
                        ui.label(RichText::new(format!("{k} kopya dublajla uyuşmadı")).font(t::f(12.5)).color(t::TEXT_DIM));
                    }
                    if kaliteler.len() > 1 {
                        ui.add_space(4.0);
                        if t::pill_small(ui, if alt_open { "Kapat" } else { "Kalite seç" }, false).clicked() {
                            acts.push(Action::ToggleAlt);
                        }
                    }
                }
                None if !loading && yt_loading => {
                    ui.spinner();
                    ui.label(RichText::new("Türkçe sesli kaynak yok, YouTube'a bakılıyor…").font(t::f(13.0)).color(t::TEXT_DIM));
                }
                None if !loading => {
                    let msg = if turkish {
                        "Türkçe sesli kaynak bulunamadı."
                    } else {
                        "Bu içerik için kaynak bulunamadı."
                    };
                    ui.label(RichText::new(msg).font(t::f(13.0)).color(t::TEXT_DIM));
                    if let Some(w) = warnings.first() {
                        ui.label(RichText::new(clip(w, 90)).font(t::f(11.5)).color(t::TEXT_FAINT));
                    }
                }
                None => {}
            }
        });
        if alt_open && kaliteler.len() > 1 {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                if t::chip(ui, "Otomatik", None, secili.is_none()).clicked() {
                    acts.push(Action::Kalite(None));
                }
                for (k, hemen) in &kaliteler {
                    let ad = if *hemen { k.clone() } else { format!("{k} · önce iner") };
                    if t::chip(ui, &ad, None, secili.as_ref() == Some(k)).clicked() {
                        acts.push(Action::Kalite(Some(k.clone())));
                    }
                }
            });
            ui.add_space(4.0);
            let not = if self.acik_oda().is_some() { "Seçince sende ve odadakilerde hazırlanır. Film, İzle'ye basınca başlar." } else { "Seçince hazırlanır. Film, İzle'ye basınca başlar." };
            ui.label(RichText::new(not).font(t::f(12.5)).color(t::TEXT_FAINT));
        }
    }

    fn episodes(&mut self, ui: &mut Ui, m: &Meta, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let d = self.detail.as_ref().unwrap();
        let season = d.season;
        let from = d.ep_from;
        let current = d.target.clone();
        let resmi = d.resmi.clone();
        // "Türkçe bölümler" açıkken aynı ızgara: dublajı olan oynar, olmayanda "Dublaj yok" yazar
        let dublajli = d.resmi_acik && resmi.len() > 1;
        let eslesti = d.resmi_eslesti;
        if dublajli && eslesti && resmi.iter().all(|v| v.kart.is_none()) {
            self.resmi_izgara(ui, "Türkçe bölümler", &resmi, &m.preview.name, acts);
            return;
        }
        let seasons: BTreeSet<u32> = m.episodes.iter().map(|e| e.season).collect();
        let all: Vec<_> = m.episodes.iter().filter(|e| e.season == season).cloned().collect();
        ui.horizontal_wrapped(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new(if dublajli { "Türkçe bölümler" } else { "Bölümler" }).font(t::fs(20.0)));
            ui.add_space(12.0);
            if dublajli && !eslesti {
                ui.spinner();
                ui.label(RichText::new("Dublajlı bölümler eşleştiriliyor…").font(t::f(13.0)).color(t::TEXT_DIM));
            }
            if seasons.len() > 1 {
                for s in &seasons {
                    let label = if *s == 0 { "Özel".to_string() } else { format!("{s}. Sezon") };
                    if t::chip(ui, &label, None, season == *s).clicked() {
                        acts.push(Action::Season(*s));
                    }
                }
            }
        });
        let anime = m.preview.kind == Kind::Anime;
        let takvim = self.takvim.clone().filter(|(id, _)| *id == m.preview.id).map(|x| x.1);
        if let Some(g) = takvim.as_ref().and_then(|b| b.gelecek()).filter(|_| !dublajli) {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                egui::Frame::new()
                    .fill(t::SURFACE)
                    .stroke(Stroke::new(1.0, t::BORDER))
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::symmetric(18, 14))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(g).font(t::fs(15.0)).color(t::READY_FG));
                            let not = "Çıkınca burada listelenir. İzliyorsan ya da listene eklediysen kendiliğinden hazırlanır, haber verilir.";
                            ui.label(RichText::new(not).font(t::f(13.0)).color(t::TEXT_DIM));
                        });
                    });
            });
        }
        // Çok uzun sezonlar (One Piece gibi) 100'erli parçalara bölünür
        let eps: Vec<_> = if all.len() as u32 > EP_CHUNK {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_space(PAD);
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                let mut start = 0u32;
                while (start as usize) < all.len() {
                    let end = ((start + EP_CHUNK) as usize).min(all.len());
                    let a = all[start as usize].episode;
                    let b = all[end - 1].episode;
                    if t::chip(ui, &format!("{a}–{b}"), None, from == start).clicked() {
                        acts.push(Action::EpRange(start));
                    }
                    start += EP_CHUNK;
                }
            });
            all.iter().skip(from as usize).take(EP_CHUNK as usize).cloned().collect()
        } else {
            all
        };
        ui.add_space(8.0);
        let avail = ui.available_width() - PAD * 2.0;
        let n = ((avail + GAP) / (280.0 + GAP)).floor().max(1.0);
        let cw = (avail - GAP * (n - 1.0)) / n;
        let watched: HashMap<String, f32> = self.history.iter().map(|h| (h.key.clone(), h.progress())).collect();
        for row in eps.chunks(n as usize) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                ui.add_space(PAD);
                for e in row {
                    let turkce = resmi.iter().find(|v| v.kart == Some((e.season, e.episode)));
                    ui.allocate_ui_with_layout(Vec2::new(cw, cw * 9.0 / 16.0 + 64.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(cw);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let ih = cw * 9.0 / 16.0;
                        if dublajli {
                            let (rect, r) = ui.allocate_exact_size(Vec2::new(cw, ih), if turkce.is_some() { Sense::click() } else { Sense::hover() });
                            if ui.is_rect_visible(rect) {
                                ui.painter().rect_filled(rect, CornerRadius::same(10), t::SURFACE_2);
                                if let Some(tx) = e.thumbnail.as_deref().and_then(|u| self.texture(u, (640, 360), &ctx)) {
                                    let ton = if turkce.is_some() { Color32::WHITE } else { Color32::from_gray(70) };
                                    t::paint_cover(ui, rect, tx.id(), tx.resolution_vec2(), 10, ton);
                                }
                                if turkce.is_some() && r.hovered() {
                                    hover_ring(ui, rect, 10, false);
                                    play_icon(ui, rect.center(), 22.0);
                                } else if turkce.is_none() && eslesti {
                                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Dublaj yok", t::fs(16.0), t::TEXT);
                                }
                            }
                            ui.add_space(6.0);
                            let ad = turkce.map(|v| v.ad.as_str()).filter(|a| *a != format!("{}. bölüm", e.episode)).unwrap_or(&e.title);
                            let renk = if turkce.is_some() { t::TEXT } else { t::TEXT_FAINT };
                            ui.add(egui::Label::new(RichText::new(format!("{}. {ad}", e.episode)).font(t::fs(13.5)).color(renk)).truncate());
                            if let Some(v) = turkce {
                                ui.label(RichText::new(format!("{} · YouTube", v.kanal)).font(t::f(12.0)).color(t::TEXT_FAINT));
                                if r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Tıkla: Türkçe izle").clicked() {
                                    acts.push(Action::WatchResmi(v.id.clone(), format!("{} · S{} B{} · {}", m.preview.name, e.season, e.episode, v.ad)));
                                }
                            }
                            return;
                        }
                        if let Some(tarih) = crate::takvim::cikmadi(e, anime, takvim.as_ref()) {
                            let (rect, _) = ui.allocate_exact_size(Vec2::new(cw, ih), Sense::hover());
                            if ui.is_rect_visible(rect) {
                                ui.painter().rect_filled(rect, CornerRadius::same(10), t::SURFACE_2);
                                if let Some(tx) = e.thumbnail.as_deref().and_then(|u| self.texture(u, (640, 360), &ctx)) {
                                    t::paint_cover(ui, rect, tx.id(), tx.resolution_vec2(), 10, Color32::from_gray(70));
                                }
                                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, tarih, t::fs(16.0), t::READY_FG);
                            }
                            ui.add_space(6.0);
                            ui.add(egui::Label::new(RichText::new(format!("{}. {}", e.episode, e.title)).font(t::fs(13.5)).color(t::TEXT_FAINT)).truncate());
                            return;
                        }
                        let (rect, r) = ui.allocate_exact_size(Vec2::new(cw, ih), Sense::click());
                        // görsel sadece ekrana gelince indirilir
                        if ui.is_rect_visible(rect) {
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
                                // üstünde durulan bölüm arkada hazırlanır, tıklanınca hemen açılır
                                if !selected {
                                    let id = egui::Id::unique(("bolum_uzerinde", &key));
                                    let simdi = ui.input(|i| i.time);
                                    let bas = ui.ctx().data_mut(|d| *d.get_temp_mut_or(id, simdi));
                                    if simdi - bas > 1.2 {
                                        acts.push(Action::BolumHazirla(e.target.clone()));
                                    } else {
                                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
                                    }
                                }
                            } else {
                                ui.ctx().data_mut(|d| d.remove::<f64>(egui::Id::unique(("bolum_uzerinde", &key))));
                            }
                        }
                        ui.add_space(6.0);
                        ui.add(egui::Label::new(RichText::new(format!("{}. {}", e.episode, e.title)).font(t::fs(13.5))).truncate());
                        // resmî kanaldaki Türkçe dublajı
                        if let Some(v) = turkce {
                            let ad = if v.ad == format!("{}. bölüm", e.episode) { "▶ Türkçe izle".to_string() } else { format!("▶ Türkçe: {}", v.ad) };
                            let r = ui.add(egui::Label::new(RichText::new(ad).font(t::fm(12.5)).color(t::TEXT).underline()).truncate().sense(Sense::click()));
                            if r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{} · YouTube", v.kanal)).clicked() {
                                acts.push(Action::WatchResmi(v.id.clone(), format!("{} · {}", m.preview.name, v.etiket())));
                            }
                        } else if let Some(o) = &e.overview {
                            ui.add(egui::Label::new(RichText::new(clip(o, 90)).font(t::f(12.0)).color(t::TEXT_FAINT)).wrap());
                        }
                        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Tıkla: hemen izle");
                        if r.clicked() {
                            acts.push(Action::FindSources(e.target.clone(), true));
                        }
                        r.context_menu(|ui| {
                            if ui.button("İzle").clicked() {
                                acts.push(Action::FindSources(e.target.clone(), true));
                                ui.close();
                            }
                            if ui.button("Bu bölümü indir").clicked() {
                                acts.push(Action::Download(e.target.clone(), None));
                                ui.close();
                            }
                        });
                    });
                }
            });
            ui.add_space(10.0);
        }
        if dublajli && eslesti {
            let kalan: Vec<_> = resmi.into_iter().filter(|v| v.kart.is_none()).collect();
            if !kalan.is_empty() {
                self.resmi_izgara(ui, "Öteki Türkçe videolar", &kalan, &m.preview.name, acts);
            }
        }
    }

    /// Katalogda karşılığı bulunmayan Türkçe videolar, kendi küçük resimleriyle.
    fn resmi_izgara(&mut self, ui: &mut Ui, baslik: &str, l: &[crate::backend::ResmiVideo], yapim: &str, acts: &mut Vec<Action>) {
        const PARCA: usize = 24;
        let ctx = ui.ctx().clone();
        let kimlik = egui::Id::unique(("resmi_izgara", yapim));
        let kac = ui.data(|d| d.get_temp::<usize>(kimlik)).unwrap_or(PARCA);
        ui.add_space(8.0);
        section_title(ui, baslik);
        ui.add_space(8.0);
        let avail = ui.available_width() - PAD * 2.0;
        let n = ((avail + GAP) / (280.0 + GAP)).floor().max(1.0);
        let cw = (avail - GAP * (n - 1.0)) / n;
        for row in l[..kac.min(l.len())].chunks(n as usize) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                ui.add_space(PAD);
                for v in row {
                    ui.allocate_ui_with_layout(Vec2::new(cw, cw * 9.0 / 16.0 + 44.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(cw);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let (rect, r) = ui.allocate_exact_size(Vec2::new(cw, cw * 9.0 / 16.0), Sense::click());
                        if ui.is_rect_visible(rect) {
                            ui.painter().rect_filled(rect, CornerRadius::same(10), t::SURFACE_2);
                            if let Some(tx) = self.texture(&format!("https://i.ytimg.com/vi/{}/mqdefault.jpg", v.id), (640, 360), &ctx) {
                                t::paint_cover(ui, rect, tx.id(), tx.resolution_vec2(), 10, Color32::WHITE);
                            }
                            if r.hovered() {
                                hover_ring(ui, rect, 10, false);
                                play_icon(ui, rect.center(), 22.0);
                            }
                        }
                        ui.add_space(6.0);
                        ui.add(egui::Label::new(RichText::new(v.etiket()).font(t::fs(13.5))).truncate());
                        ui.label(RichText::new(format!("{} · YouTube", v.kanal)).font(t::f(12.0)).color(t::TEXT_FAINT));
                        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            acts.push(Action::WatchResmi(v.id.clone(), format!("{yapim} · {}", v.etiket())));
                        }
                    });
                }
            });
            ui.add_space(10.0);
        }
        if l.len() > kac {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                if t::pill_small(ui, &format!("Daha fazla göster ({})", l.len() - kac), false).clicked() {
                    ui.data_mut(|d| d.insert_temp(kimlik, kac + PARCA));
                }
            });
        }
    }

    fn reviews(&mut self, ui: &mut Ui, reviews: &[tmdb::Review]) {
        ui.add_space(6.0);
        section_title(ui, "Yorumlar");
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new("TMDB kullanıcı yorumları").font(t::f(12.0)).color(t::TEXT_FAINT));
        });
        ui.add_space(6.0);
        let w = 380.0;
        let n = reviews.len();
        let list = reviews.to_vec();
        self.carousel(ui, "reviews", n, w * 0.4, &mut |_, ui, i| {
            let r = &list[i];
            egui::Frame::new()
                .fill(t::SURFACE)
                .stroke(Stroke::new(1.0, t::BORDER))
                .corner_radius(14.0)
                .inner_margin(egui::Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(w - 32.0);
                    ui.set_height(170.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&r.author).font(t::fs(13.5)));
                            if let Some(v) = r.rating {
                                ui.label(RichText::new(format!("★ {v:.0}/10")).font(t::fs(12.0)).color(t::STAR));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(format!("{} · {}", r.source, r.date)).font(t::f(11.5)).color(t::TEXT_FAINT));
                            });
                        });
                        let text = r.content.replace("\r\n", " ").replace('\n', " ");
                        ui.add(egui::Label::new(RichText::new(clip(&text, 300)).font(t::f(13.0)).color(t::TEXT_DIM)).wrap());
                        if let Some(u) = &r.url {
                            ui.hyperlink_to(RichText::new("Devamını oku").font(t::fm(12.0)).color(t::TEXT_DIM), u);
                        }
                    });
                });
        });
        ui.add_space(18.0);
    }

    // ------------------------------------------------------------------ oyuncu sayfası

    pub(super) fn person_view(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        ui.add_space(self.nav_h + 14.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            let back = ui.add(egui::Label::new(RichText::new("‹  Geri dön").font(t::fm(13.0)).color(t::TEXT_DIM)).sense(Sense::click()));
            if back.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                acts.push(Action::PersonBack);
            }
        });
        ui.add_space(16.0);
        let Some(ps) = self.person.as_ref() else { return };
        if let Some(e) = &ps.error {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.label(RichText::new(e).color(t::DANGER));
            });
            return;
        }
        let Some(pg) = ps.page.clone() else {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.spinner();
            });
            return;
        };
        let w = ui.available_width();
        ui.horizontal_top(|ui| {
            ui.add_space(PAD);
            let pw = 200.0;
            let (pr, _) = ui.allocate_exact_size(Vec2::new(pw, pw * 1.5), Sense::hover());
            ui.painter().rect_filled(pr, CornerRadius::same(14), t::SURFACE_2);
            if let Some(tx) = pg.photo.as_deref().and_then(|u| self.texture(u, (400, 600), &ctx)) {
                t::paint_cover(ui, pr, tx.id(), tx.resolution_vec2(), 14, Color32::WHITE);
            } else {
                ui.painter().text(pr.center(), egui::Align2::CENTER_CENTER, initials(&pg.name), t::fd(48.0), t::TEXT_FAINT);
            }
            ui.add_space(28.0);
            ui.vertical(|ui| {
                ui.set_max_width((w - pw - PAD * 2.0 - 40.0).min(760.0));
                ui.label(RichText::new("Oyuncu").font(t::fm(13.0)).color(t::TEXT_DIM));
                ui.label(RichText::new(&pg.name).font(t::fd(42.0)));
                if !pg.born.is_empty() {
                    ui.label(RichText::new(&pg.born).font(t::f(13.5)).color(t::TEXT_DIM));
                }
                ui.add_space(8.0);
                if !pg.bio.is_empty() {
                    ui.add(egui::Label::new(RichText::new(clip(&pg.bio, 700)).font(t::f(14.0)).color(t::TEXT_DIM)).wrap());
                }
            });
        });
        ui.add_space(26.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new(format!("Oynadığı yapımlar · {}", pg.credits.len())).font(t::fs(20.0)));
        });
        ui.add_space(10.0);
        let avail = ui.available_width() - PAD * 2.0;
        let n = ((avail + GAP) / (176.0 + GAP)).floor().max(2.0);
        let cw = (avail - GAP * (n - 1.0)) / n;
        for row in pg.credits.chunks(n as usize) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                ui.add_space(PAD);
                for p in row {
                    self.poster_card(ui, p, cw, acts);
                }
            });
            ui.add_space(14.0);
        }
        ui.add_space(30.0);
    }

    // ------------------------------------------------------------------ Kütüphanem

    pub(super) fn library_view(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new("Kütüphanem").font(t::fd(34.0)));
        });
        ui.add_space(12.0);
        let dl_active = self.downloads.snapshot().iter().filter(|i| i.active()).count();
        let tab = self.lib_tab;
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.spacing_mut().item_spacing.x = 8.0;
            let dl_label = if dl_active > 0 { format!("İndirilenler · {dl_active} iniyor") } else { "İndirilenler".into() };
            for (t_, label) in [
                (LibTab::Continue, "İzlemeye devam".to_string()),
                (LibTab::Watched, "İzlediklerim".to_string()),
                (LibTab::Downloads, dl_label),
                (LibTab::TorBox, "TorBox dosyaları".to_string()),
            ] {
                if t::chip(ui, &label, None, tab == t_).clicked() {
                    acts.push(Action::LibTab(t_));
                }
            }
        });
        ui.add_space(18.0);
        match tab {
            LibTab::Continue => {
                let items = history::devam(&self.history);
                if items.is_empty() {
                    self.empty_note(ui, "Yarım bıraktığın bir şey yok. İzlemeye başladıkların burada görünür.");
                }
                let avail = ui.available_width() - PAD * 2.0;
                let n = ((avail + GAP) / (300.0 + GAP)).floor().max(1.0);
                let w = (avail - GAP * (n - 1.0)) / n;
                for row in items.chunks(n as usize) {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        ui.add_space(PAD);
                        for e in row {
                            self.continue_card(ui, e, w, acts);
                        }
                    });
                    ui.add_space(14.0);
                }
            }
            LibTab::Watched => {
                // dizilerde her bölüm ayrı kayıt; yapım başına bir kart
                let mut seen = std::collections::HashSet::new();
                let items: Vec<Entry> = self.history.iter().filter(|e| seen.insert(if e.meta_id.is_empty() { e.key.clone() } else { e.meta_id.clone() })).cloned().collect();
                if items.is_empty() {
                    self.empty_note(ui, "Henüz bir şey izlemedin.");
                }
                let previews: Vec<(Entry, Preview)> = items
                    .into_iter()
                    .map(|e| {
                        let p = Preview {
                            id: e.meta_id.clone(),
                            kind: Kind::from_key(&e.kind),
                            stype: e.stype.clone(),
                            name: self.local.title(&e.meta_id, &e.title).to_string(),
                            poster: e.poster.clone(),
                            year: None,
                            background: e.background.clone(),
                            rating: None,
                            description: None,
                            genres: vec![],
                        };
                        (e, p)
                    })
                    .collect();
                let avail = ui.available_width() - PAD * 2.0;
                let n = ((avail + GAP) / (176.0 + GAP)).floor().max(2.0);
                let w = (avail - GAP * (n - 1.0)) / n;
                for row in previews.chunks(n as usize) {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        ui.add_space(PAD);
                        for (e, p) in row {
                            let mut tmp = Vec::new();
                            self.poster_card(ui, p, w, &mut tmp);
                            if !tmp.is_empty() {
                                acts.push(Action::OpenEntry(e.clone()));
                            }
                        }
                    });
                    ui.add_space(14.0);
                }
            }
            LibTab::Downloads => self.downloads_view(ui, acts),
            LibTab::TorBox => self.torbox_view(ui, acts),
        }
        ui.add_space(30.0);
    }

    fn empty_note(&self, ui: &mut Ui, text: &str) {
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new(text).color(t::TEXT_DIM));
        });
    }

    fn downloads_view(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let items = self.downloads.snapshot();
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new(format!("Klasör: {}", downloads::folder().display())).font(t::f(12.5)).color(t::TEXT_FAINT));
            if t::pill_small(ui, "Klasörü aç", false).clicked() {
                acts.push(Action::OpenFolder);
            }
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.web_input)
                    .hint_text(RichText::new("Bağlantı ya da magnet yapıştır").color(t::TEXT_FAINT))
                    .font(t::f(14.0))
                    .margin(Vec2::new(14.0, 9.0))
                    .desired_width((ui.available_width() - PAD - 130.0).min(820.0)),
            );
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (t::pill_small(ui, "İndir", true).clicked() || enter) && !self.web_input.trim().is_empty() {
                acts.push(Action::WebIndir(self.web_input.trim().to_string()));
            }
        });
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new("Mega, MediaFire, Google Drive, GitHub gibi siteler ve magnet. Önce TorBox indirir, sonra hızlıca bilgisayarına iner.").font(t::f(12.5)).color(t::TEXT_FAINT));
        });
        ui.add_space(14.0);
        if items.is_empty() {
            self.empty_note(ui, "Henüz indirme yok. Bir filmin ya da dizinin sayfasında İndir'e bas; dosya Masaüstüne iner.");
        }
        if items.iter().any(|i| i.active()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        let w = (ui.available_width() - PAD * 2.0).min(960.0);
        for it in items {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                egui::Frame::new()
                    .fill(t::SURFACE)
                    .stroke(Stroke::new(1.0, t::BORDER))
                    .corner_radius(14.0)
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(w - 28.0);
                        ui.horizontal(|ui| {
                            let (pr, _) = ui.allocate_exact_size(Vec2::new(54.0, 80.0), Sense::hover());
                            ui.painter().rect_filled(pr, CornerRadius::same(8), t::SURFACE_2);
                            if let Some(tx) = self.poster_tex(it.poster.as_deref(), &ctx) {
                                t::paint_cover(ui, pr, tx.id(), tx.resolution_vec2(), 8, Color32::WHITE);
                            }
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                ui.set_width(w - 28.0 - 62.0 - 250.0);
                                ui.add(egui::Label::new(RichText::new(it.label()).font(t::fs(14.5))).truncate());
                                let status = match it.state {
                                    DlState::Downloading if it.total > 0 => format!(
                                        "%{:.0} · {} / {} · {}",
                                        it.progress() * 100.0,
                                        human_size(it.done),
                                        human_size(it.total),
                                        speed_label(it.speed)
                                    ),
                                    _ => it.status.clone(),
                                };
                                let color = if it.state == DlState::Failed { t::DANGER } else { t::TEXT_DIM };
                                ui.label(RichText::new(clip(&status, 110)).font(t::f(12.5)).color(color));
                                if it.active() {
                                    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
                                    t::progress_bar(ui, r, it.progress());
                                }
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                match it.state {
                                    DlState::Done => {
                                        if t::pill_small(ui, "Sil", false).on_hover_text("Dosyayı da siler").clicked() {
                                            acts.push(Action::DlRemove(it.key.clone(), true));
                                        }
                                        if it.baglanti.is_some() && !it.path.as_ref().is_some_and(|p| play::is_video(&p.to_string_lossy())) {
                                            if t::pill_small(ui, "Klasörü aç", true).clicked() {
                                                acts.push(Action::OpenFolder);
                                            }
                                        } else if t::pill_small(ui, "▶ Oynat", true).clicked() {
                                            acts.push(Action::PlayDownload(it.key.clone()));
                                        }
                                    }
                                    DlState::Preparing | DlState::Downloading => {
                                        if t::pill_small(ui, "İptal", false).clicked() {
                                            acts.push(Action::DlCancel(it.key.clone()));
                                        }
                                    }
                                    DlState::Failed | DlState::Canceled => {
                                        if t::pill_small(ui, "Kaldır", false).clicked() {
                                            acts.push(Action::DlRemove(it.key.clone(), true));
                                        }
                                        if t::pill_small(ui, "Tekrar dene", true).clicked() {
                                            acts.push(Action::DlRetry(it.key.clone()));
                                        }
                                    }
                                }
                            });
                        });
                    });
            });
            ui.add_space(8.0);
        }
    }

    fn torbox_view(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new("TorBox hesabına eklenmiş dosyalar").font(t::f(13.0)).color(t::TEXT_DIM));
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
                ui.label(RichText::new(clip(e, 200)).color(t::DANGER));
            });
        }
        if !self.lib_loading && self.lib_error.is_none() && self.library.is_empty() {
            self.empty_note(ui, "TorBox hesabında dosya yok.");
        }
        let w = (ui.available_width() - PAD * 2.0).min(960.0);
        for tr in self.library.clone() {
            let videos: Vec<TbFile> = tr.files.iter().filter(|f| play::is_video(&f.name)).cloned().collect();
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                egui::Frame::new()
                    .fill(t::SURFACE)
                    .stroke(Stroke::new(1.0, t::BORDER))
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::symmetric(18, 14))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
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
                                    ui.label(RichText::new(format!("{} video", videos.len())).color(t::TEXT_FAINT).font(t::f(12.0)));
                                });
                            });
                            // uzun sezon paketlerinde liste açılır kapanır
                            let show = |ui: &mut Ui, acts: &mut Vec<Action>| {
                                for f in &videos {
                                    ui.horizontal(|ui| {
                                        let r = ui.add_enabled_ui(tr.ready(), |ui| t::pill_small(ui, "Oynat", false)).inner;
                                        if r.clicked() {
                                            acts.push(Action::PlayLib(tr.id, f.clone()));
                                        }
                                        let name = f.short_name.rsplit('/').next().unwrap_or(&f.short_name).to_string();
                                        ui.add(egui::Label::new(RichText::new(name).font(t::f(13.0)).color(t::TEXT_DIM)).truncate());
                                    });
                                }
                            };
                            if videos.len() <= 3 {
                                show(ui, acts);
                            } else {
                                egui::CollapsingHeader::new(RichText::new(format!("{} dosyayı göster", videos.len())).font(t::f(12.5)).color(t::TEXT_DIM))
                                    .id_salt(("tb", tr.id))
                                    .show(ui, |ui| show(ui, acts));
                            }
                        });
                    });
            });
            ui.add_space(8.0);
        }
    }
}

/// Resmî kanaldaki Türkçe bölümlerin düğmesi: tek video hemen oynar, çoksa liste açılır.
fn resmi_dugme(ui: &mut Ui, resmi: &[crate::backend::ResmiVideo], acik: bool, ad: &str, acts: &mut Vec<Action>) {
    match resmi {
        [] => {}
        [v] => {
            if t::chip(ui, "▶ Türkçe izle · YouTube", None, false).on_hover_text(&v.kanal).clicked() {
                acts.push(Action::WatchResmi(v.id.clone(), format!("{ad} · {}", v.etiket())));
            }
        }
        l => {
            let yazi = format!("Türkçe bölümler ({}) · YouTube", l.len());
            if t::chip(ui, &yazi, None, acik).on_hover_text("Resmî kanallardan Türkçe tam bölümler").clicked() {
                acts.push(Action::ToggleResmi);
            }
        }
    }
}
