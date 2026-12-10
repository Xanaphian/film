//! Spor sekmesi: Türkiye'de en çok takip edilen futbol ve basketbol takımlarının
//! fikstürü, canlı skorları ve sonuçları.
//!
//! Veri kaynakları (anahtar gerektirmez):
//! - Futbol: ESPN'in herkese açık site API'si (site.web.api.espn.com). Süper Lig,
//!   UEFA kupaları ve hazırlık maçları dahil takımın bütün maçları.
//! - Basketbol: EuroLeague'in resmi API'si (api-live.euroleague.net). EuroLeague ve
//!   EuroCup maçları.
//!
//! Canlı yayın: korsan yayın yok. Her maçın yanında Türkiye'deki resmi yayıncı
//! gösterilir ve varsa resmi (ücretsiz ya da abonelikli) izleme sayfası açılır.
use crate::spor::*;
use crate::theme as t;
use egui::{Align, Color32, CornerRadius, Layout, RichText, Sense, Stroke, TextureHandle, Ui, Vec2};
#[cfg(test)]
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

const PAD: f32 = 36.0;

/// Canlı maç varken skorların yenilenme aralığı
const LIVE_REFRESH: Duration = Duration::from_secs(30);
/// Canlı maç yokken listenin bayatlama süresi
const IDLE_REFRESH: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Upcoming,
    Results,
}

#[derive(Default)]
struct TeamData {
    matches: Vec<Match>,
    loading: bool,
    error: Option<String>,
    fetched: Option<Instant>,
}

pub struct Sports {
    sport: Sport,
    selected: usize,
    filter: Filter,
    data: HashMap<usize, TeamData>,
    tx: Sender<(usize, Result<Vec<Match>, String>)>,
    rx: Receiver<(usize, Result<Vec<Match>, String>)>,
    scrolled_to: HashSet<usize>,
}

impl Default for Sports {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self { sport: Sport::Football, selected: 0, filter: Filter::All, data: HashMap::new(), tx, rx, scrolled_to: HashSet::new() }
    }
}


// ----- arayüz

impl Sports {
    fn load(&mut self, idx: usize, ctx: &egui::Context) {
        let d = self.data.entry(idx).or_default();
        if d.loading {
            return;
        }
        d.loading = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = fetch_idx(idx);
            let _ = tx.send((idx, r));
            ctx.request_repaint();
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((idx, r)) = self.rx.try_recv() {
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
        if need {
            self.load(idx, ctx);
        }
        ctx.request_repaint_after(if live { Duration::from_secs(5) } else { Duration::from_secs(60) });
    }

    /// `tex`: adres → doku (uygulamanın ortak görsel önbelleği)
    pub fn ui(&mut self, ui: &mut Ui, tex: &mut dyn FnMut(&str) -> Option<TextureHandle>) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new("Spor").font(t::fd(30.0)));
            ui.add_space(18.0);
            for (s, label) in [(Sport::Football, "Futbol"), (Sport::Basketball, "Basketbol")] {
                if t::chip(ui, label, None, self.sport == s).clicked() && self.sport != s {
                    self.sport = s;
                    self.selected = TEAMS.iter().position(|tm| tm.sport == s).unwrap_or(0);
                }
            }
        });
        ui.add_space(16.0);

        // Takım seçici
        egui::ScrollArea::horizontal()
            .id_salt("sports-teams")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.add_space(PAD);
                    for (i, team) in TEAMS.iter().enumerate().filter(|(_, tm)| tm.sport == self.sport) {
                        if self.team_card(ui, i, team, tex).clicked() {
                            self.selected = i;
                            self.filter = Filter::All;
                        }
                    }
                    ui.add_space(PAD);
                });
            });
        ui.add_space(22.0);

        let idx = self.selected;
        let team = &TEAMS[idx];
        let (matches, loading, error) = match self.data.get(&idx) {
            Some(d) => (d.matches.clone(), d.loading, d.error.clone()),
            None => (vec![], true, None),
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
                for (f, label) in [(Filter::Results, "Sonuçlar"), (Filter::Upcoming, "Fikstür"), (Filter::All, "Tümü")] {
                    if t::chip(ui, label, None, self.filter == f).clicked() {
                        self.filter = f;
                        self.scrolled_to.remove(&idx);
                    }
                }
            });
        });
        ui.add_space(10.0);

        if let Some(e) = &error {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.label(RichText::new(format!("Maçlar alınamadı: {e}")).color(t::DANGER).font(t::f(12.5)));
            });
            ui.add_space(8.0);
        }

        // Canlı maçlar en üstte
        let live: Vec<&Match> = matches.iter().filter(|m| m.state == State::Live).collect();
        for m in &live {
            self.live_card(ui, m, tex);
            ui.add_space(14.0);
        }

        let list: Vec<&Match> = match self.filter {
            Filter::All => matches.iter().filter(|m| m.state != State::Live).collect(),
            Filter::Upcoming => matches.iter().filter(|m| m.state == State::Pre).collect(),
            Filter::Results => matches.iter().rev().filter(|m| m.state == State::Post).collect(),
        };
        if list.is_empty() && !loading && error.is_none() {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.label(RichText::new("Bu listede maç yok.").color(t::TEXT_DIM));
            });
        }
        // "Tümü"nde ilk açılışta sıradaki maça kaydır
        let first_upcoming = matches.iter().filter(|m| m.state != State::Live).position(|m| m.state == State::Pre);
        let mut last_month = None;
        for (i, m) in list.iter().enumerate() {
            let month = {
                let (y, mo, _) = civil_from_days((m.start + TR_OFFSET).div_euclid(86_400));
                (y, mo)
            };
            if last_month != Some(month) {
                last_month = Some(month);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    let names = ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];
                    ui.label(RichText::new(format!("{} {}", names[(month.1 - 1) as usize], month.0)).font(t::fm(12.5)).color(t::TEXT_FAINT));
                });
                ui.add_space(6.0);
            }
            let r = self.match_row(ui, m, tex);
            if self.filter == Filter::All && Some(i) == first_upcoming && !self.scrolled_to.contains(&idx) && !matches.is_empty() {
                self.scrolled_to.insert(idx);
                r.scroll_to_me(Some(Align::Center));
            }
            ui.add_space(6.0);
        }

        ui.add_space(24.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(PAD);
            ui.set_max_width(ui.available_width() - PAD);
            ui.label(
                RichText::new(
                    "Saatler Türkiye saatidir. Canlı skorlar maç sırasında 30 saniyede bir yenilenir. \
                     Yayınlar yalnızca resmi yayıncıların sayfasına yönlendirir.",
                )
                .font(t::f(12.0))
                .color(t::TEXT_FAINT),
            );
        });
        ui.add_space(30.0);
    }

    fn team_card(&self, ui: &mut Ui, idx: usize, team: &Team, tex: &mut dyn FnMut(&str) -> Option<TextureHandle>) -> egui::Response {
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

    fn live_card(&self, ui: &mut Ui, m: &Match, tex: &mut dyn FnMut(&str) -> Option<TextureHandle>) {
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
                        live_badge(ui);
                        ui.label(RichText::new(&m.detail).font(t::fs(13.0)).color(t::TEXT));
                        ui.label(RichText::new(&m.competition).font(t::f(12.5)).color(t::TEXT_DIM));
                    });
                    ui.add_space(12.0);
                    let row_w = ui.available_width();
                    ui.horizontal(|ui| {
                        let side_w = (row_w - 140.0) / 2.0;
                        side_block(ui, &m.home, side_w, true, 44.0, tex);
                        ui.allocate_ui_with_layout(Vec2::new(140.0, 48.0), Layout::centered_and_justified(egui::Direction::TopDown), |ui| {
                            let s = format!("{}  –  {}", m.home.score.as_deref().unwrap_or("0"), m.away.score.as_deref().unwrap_or("0"));
                            ui.label(RichText::new(s).font(t::fd(30.0)).color(t::TEXT));
                        });
                        side_block(ui, &m.away, side_w, false, 44.0, tex);
                    });
                    ui.add_space(12.0);
                    watch_line(ui, m);
                });
        });
    }

    fn match_row(&self, ui: &mut Ui, m: &Match, tex: &mut dyn FnMut(&str) -> Option<TextureHandle>) -> egui::Response {
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            let w = ui.available_width() - PAD;
            egui::Frame::new()
                .fill(t::SURFACE)
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.set_width(w - 32.0);
                    let total = ui.available_width();
                    ui.horizontal(|ui| {
                        // Tarih
                        let (day, time) = tr_date_time(m.start);
                        ui.allocate_ui_with_layout(Vec2::new(96.0, 36.0), Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(RichText::new(day).font(t::fm(12.5)).color(t::TEXT_DIM));
                            let tcol = if m.state == State::Post { t::TEXT_FAINT } else { t::TEXT };
                            ui.label(RichText::new(time).font(t::fs(14.0)).color(tcol));
                        });
                        let right_w = 210.0;
                        let mid = (total - 96.0 - right_w - 24.0).max(260.0);
                        let side_w = (mid - 90.0) / 2.0;
                        side_block(ui, &m.home, side_w, true, 26.0, tex);
                        ui.allocate_ui_with_layout(Vec2::new(90.0, 36.0), Layout::centered_and_justified(egui::Direction::TopDown), |ui| {
                            match (&m.home.score, &m.away.score) {
                                (Some(a), Some(b)) => {
                                    ui.label(RichText::new(format!("{a} – {b}")).font(t::fs(17.0)).color(t::TEXT));
                                }
                                _ => {
                                    ui.label(RichText::new(if m.detail.is_empty() { "vs" } else { &m.detail }).font(t::fm(13.0)).color(t::TEXT_FAINT));
                                }
                            }
                        });
                        side_block(ui, &m.away, side_w, false, 26.0, tex);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.allocate_ui_with_layout(Vec2::new(right_w, 36.0), Layout::top_down(Align::Max), |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(RichText::new(&m.competition).font(t::fm(12.0)).color(t::TEXT_DIM));
                                if m.state == State::Pre {
                                    if let Some((who, url)) = broadcaster(&m.competition) {
                                        let short = who.split(" · ").next().unwrap_or(who);
                                        let r = ui.add(egui::Label::new(RichText::new(format!("📺 {short}")).font(t::f(11.5)).color(t::TEXT_FAINT)).sense(Sense::click()));
                                        let r = r.on_hover_text(who);
                                        if let Some(u) = url {
                                            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                                ui.ctx().open_url(egui::OpenUrl::new_tab(u));
                                            }
                                        }
                                    }
                                } else if let Some(v) = &m.venue {
                                    ui.add(egui::Label::new(RichText::new(v).font(t::f(11.5)).color(t::TEXT_FAINT)).truncate());
                                }
                            });
                        });
                    });
                });
        })
        .response
    }
}

fn live_badge(ui: &mut Ui) {
    let g = ui.painter().layout_no_wrap("CANLI".into(), t::fs(11.0), Color32::WHITE);
    let (rect, _) = ui.allocate_exact_size(g.size() + Vec2::new(20.0, 8.0), Sense::hover());
    let pulse = ((ui.input(|i| i.time) * 2.5).sin() * 0.5 + 0.5) as f32;
    ui.painter().rect_filled(rect, CornerRadius::same(255), Color32::from_rgb(200, 40, 45));
    ui.painter().circle_filled(rect.left_center() + Vec2::new(8.0, 0.0), 2.5, t::alpha(Color32::WHITE, (120.0 + pulse * 135.0) as u8));
    ui.painter().galley(rect.min + Vec2::new(13.0, 4.0), g, Color32::WHITE);
}

fn watch_line(ui: &mut Ui, m: &Match) {
    ui.horizontal(|ui| match broadcaster(&m.competition) {
        Some((who, url)) => {
            ui.label(RichText::new(format!("Yayın: {who}")).font(t::f(12.5)).color(t::TEXT_DIM));
            if let Some(u) = url {
                if t::pill_small(ui, "Resmi yayını aç", true).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(u));
                }
            }
        }
        None => {
            ui.label(RichText::new("Bu maç için Türkiye'de bilinen resmi bir yayın yok.").font(t::f(12.5)).color(t::TEXT_FAINT));
        }
    });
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

/// Takım adı + arma; ev sahibi sağa, deplasman sola yaslı
fn side_block(ui: &mut Ui, s: &Side, w: f32, home: bool, crest: f32, tex: &mut dyn FnMut(&str) -> Option<TextureHandle>) {
    let h = crest.max(36.0);
    let layout = if home { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
    ui.allocate_ui_with_layout(Vec2::new(w, h), layout, |ui| {
        ui.set_width(w);
        ui.spacing_mut().item_spacing.x = 10.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(crest), Sense::hover());
        let tx = s.crest.as_deref().and_then(|u| tex(u));
        paint_crest(ui, rect, tx.as_ref(), &s.name);
        let strong = s.winner;
        let col = if strong || s.score.is_none() { t::TEXT } else { t::TEXT_DIM };
        let font = if crest > 30.0 { t::fs(17.0) } else if strong { t::fs(14.0) } else { t::fm(14.0) };
        ui.add(egui::Label::new(RichText::new(&s.name).font(font).color(col)).truncate());
    });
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
        assert!(broadcaster("Şampiyonlar Ligi").unwrap().0.contains("TRT"));
    }
}
