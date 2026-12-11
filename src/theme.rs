//! Görsel dil: renkler, yazı tipleri ve özel çizilmiş bileşenler.

use egui::{
    epaint::{Mesh, RectShape},
    Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Response, Sense, Stroke, TextureId, Ui, Vec2,
};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(10, 10, 12);
pub const SURFACE: Color32 = Color32::from_rgb(20, 20, 23);
pub const SURFACE_2: Color32 = Color32::from_rgb(29, 29, 34);
pub const SURFACE_3: Color32 = Color32::from_rgb(40, 40, 46);
pub const BORDER: Color32 = Color32::from_rgb(38, 38, 44);
pub const TEXT: Color32 = Color32::from_rgb(242, 242, 244);
pub const TEXT_DIM: Color32 = Color32::from_rgb(160, 160, 168);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(105, 105, 114);
/// "Hemen hazır" rozeti: sıcak bej
pub const READY_BG: Color32 = Color32::from_rgb(58, 48, 30);
pub const READY_FG: Color32 = Color32::from_rgb(236, 214, 170);
pub const STAR: Color32 = Color32::from_rgb(245, 197, 66);
pub const DANGER: Color32 = Color32::from_rgb(240, 110, 100);

pub fn medium() -> FontFamily {
    FontFamily::Name("medium".into())
}
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}
pub fn display() -> FontFamily {
    FontFamily::Name("display".into())
}

pub fn f(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn fm(size: f32) -> FontId {
    FontId::new(size, medium())
}
pub fn fs(size: f32) -> FontId {
    FontId::new(size, semibold())
}
pub fn fd(size: f32) -> FontId {
    FontId::new(size, display())
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let add = |fonts: &mut egui::FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(egui::FontData::from_static(bytes)));
    };
    add(&mut fonts, "inter", include_bytes!("../assets/fonts/Inter-Regular.otf"));
    add(&mut fonts, "inter-medium", include_bytes!("../assets/fonts/Inter-Medium.otf"));
    add(&mut fonts, "inter-semibold", include_bytes!("../assets/fonts/Inter-SemiBold.otf"));
    add(&mut fonts, "inter-display", include_bytes!("../assets/fonts/InterDisplay-Bold.otf"));

    // Varsayılan yazı tipleri yedek olarak kalsın (simgeler, emoji)
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let fam = |first: &str| {
        let mut v = vec![first.to_string()];
        v.extend(fallback.iter().cloned());
        v
    };
    fonts.families.insert(FontFamily::Proportional, fam("inter"));
    fonts.families.insert(medium(), fam("inter-medium"));
    fonts.families.insert(semibold(), fam("inter-semibold"));
    fonts.families.insert(display(), fam("inter-display"));
    ctx.set_fonts(fonts);

    let mut style = (*ctx.global_style()).clone();
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.extreme_bg_color = SURFACE_2;
    v.faint_bg_color = SURFACE;
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = TEXT;
    v.selection.bg_fill = Color32::from_rgb(70, 70, 80);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_DIM);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(10);
    }
    v.widgets.inactive.weak_bg_fill = SURFACE_2;
    v.widgets.inactive.bg_fill = SURFACE_2;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.hovered.weak_bg_fill = SURFACE_3;
    v.widgets.hovered.bg_fill = SURFACE_3;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(70, 70, 78));
    v.widgets.active.weak_bg_fill = SURFACE_3;
    v.window_corner_radius = CornerRadius::same(14);
    style.visuals = v;
    style.spacing.item_spacing = Vec2::new(10.0, 10.0);
    style.spacing.button_padding = Vec2::new(14.0, 7.0);
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating = true;
    style.text_styles.insert(egui::TextStyle::Body, f(14.0));
    style.text_styles.insert(egui::TextStyle::Button, fm(14.0));
    style.text_styles.insert(egui::TextStyle::Small, f(12.0));
    style.text_styles.insert(egui::TextStyle::Heading, fd(22.0));
    ctx.set_global_style(style);
}

/// Hap şeklinde buton. `primary`: beyaz zemin, siyah yazı.
pub fn pill(ui: &mut Ui, text: &str, primary: bool) -> Response {
    pill_sized(ui, text, primary, 15.0, Vec2::new(22.0, 11.0))
}

pub fn pill_small(ui: &mut Ui, text: &str, primary: bool) -> Response {
    pill_sized(ui, text, primary, 13.0, Vec2::new(14.0, 7.0))
}

pub fn pill_sized(ui: &mut Ui, text: &str, primary: bool, size: f32, pad: Vec2) -> Response {
    let font = fs(size);
    let color = if primary { Color32::from_rgb(12, 12, 14) } else { TEXT };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let desired = galley.size() + pad * 2.0;
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let fill = match (primary, hovered) {
            (true, false) => Color32::from_rgb(244, 244, 246),
            (true, true) => Color32::WHITE,
            (false, false) => Color32::from_rgba_unmultiplied(255, 255, 255, 20),
            (false, true) => Color32::from_rgba_unmultiplied(255, 255, 255, 36),
        };
        let stroke = if primary { Stroke::NONE } else { Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 26)) };
        ui.painter().rect(rect, CornerRadius::same(255), fill, stroke, egui::StrokeKind::Inside);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Filtre çipi (seçili olan beyaz).
pub fn chip(ui: &mut Ui, text: &str, count: Option<usize>, selected: bool) -> Response {
    let label = match count {
        Some(n) => format!("{text}  {n}"),
        None => text.to_string(),
    };
    let font = fm(12.5);
    let color = if selected { Color32::from_rgb(12, 12, 14) } else { TEXT_DIM };
    let galley = ui.painter().layout_no_wrap(label, font, color);
    let (rect, resp) = ui.allocate_exact_size(galley.size() + Vec2::new(24.0, 12.0), Sense::click());
    let fill = if selected {
        Color32::from_rgb(240, 240, 242)
    } else if resp.hovered() {
        SURFACE_3
    } else {
        SURFACE_2
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(255),
        fill,
        if selected { Stroke::NONE } else { Stroke::new(1.0, BORDER) },
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[derive(Clone, Copy)]
pub enum BadgeKind {
    Plain,
    Strong,
    Ready,
}

/// Küçük köşeli rozet (4K, Dolby Vision, Hemen hazır...).
pub fn badge(ui: &mut Ui, text: &str, kind: BadgeKind) {
    let (fill, fg, stroke) = match kind {
        BadgeKind::Plain => (SURFACE_2, TEXT_DIM, Stroke::new(1.0, BORDER)),
        BadgeKind::Strong => (Color32::from_rgb(232, 232, 236), Color32::from_rgb(14, 14, 16), Stroke::NONE),
        BadgeKind::Ready => (READY_BG, READY_FG, Stroke::NONE),
    };
    let galley = ui.painter().layout_no_wrap(text.to_string(), fs(11.0), fg);
    let (rect, _) = ui.allocate_exact_size(galley.size() + Vec2::new(12.0, 6.0), Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(5), fill, stroke, egui::StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
}

/// Dokuyu dikdörtgeni dolduracak şekilde (kırparak) çizer.
pub fn paint_cover(ui: &Ui, rect: Rect, tex: TextureId, tex_size: Vec2, radius: u8, tint: Color32) {
    let ta = tex_size.x / tex_size.y.max(1.0);
    let ra = rect.width() / rect.height().max(1.0);
    let uv = if ta > ra {
        let w = ra / ta;
        Rect::from_min_max(Pos2::new((1.0 - w) / 2.0, 0.0), Pos2::new((1.0 + w) / 2.0, 1.0))
    } else {
        let h = ta / ra;
        // posterlerde üst kısım önemli: hafif yukarıdan kırp
        let top = (1.0 - h) * 0.3;
        Rect::from_min_max(Pos2::new(0.0, top), Pos2::new(1.0, top + h))
    };
    ui.painter().add(
        RectShape::filled(rect, CornerRadius::same(radius), tint).with_texture(tex, uv),
    );
}

/// Dikey degrade (üstten alta).
pub fn vgradient(ui: &Ui, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    ui.painter().add(mesh);
}

/// Yatay degrade (soldan sağa).
pub fn hgradient(ui: &Ui, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    ui.painter().add(mesh);
}

pub fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// İnce ilerleme çubuğu.
pub fn progress_bar(ui: &Ui, rect: Rect, frac: f32) {
    ui.painter().rect_filled(rect, CornerRadius::same(2), Color32::from_rgba_unmultiplied(255, 255, 255, 40));
    let mut done = rect;
    done.set_width(rect.width() * frac.clamp(0.0, 1.0));
    ui.painter().rect_filled(done, CornerRadius::same(2), TEXT);
}

/// Bölüm başlığı + sağda küçük not.
pub fn section_header(ui: &mut Ui, title: &str, note: Option<&str>) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).font(fs(18.0)).color(TEXT));
        if let Some(n) = note {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(n).font(f(12.5)).color(TEXT_FAINT));
            });
        }
    });
}

/// Açma/kapama anahtarı
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let size = Vec2::new(42.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let off_bg = if resp.hovered() { SURFACE_3 } else { Color32::from_rgb(52, 52, 58) };
    let bg = lerp_color(off_bg, Color32::from_rgb(240, 240, 242), t);
    ui.painter().rect_filled(rect, CornerRadius::same(255), bg);
    let r = rect.height() / 2.0 - 3.0;
    let x = egui::lerp(rect.left() + 3.0 + r..=rect.right() - 3.0 - r, t);
    let knob = lerp_color(TEXT, Color32::from_rgb(14, 14, 16), t);
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), r, knob);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Parçalı seçim (Küçük | Orta | Büyük). Değişince true döner.
pub fn segmented(ui: &mut Ui, value: &mut usize, items: &[&str]) -> bool {
    let font = fm(13.0);
    let pad = Vec2::new(14.0, 7.0);
    let galleys: Vec<_> = items
        .iter()
        .map(|s| ui.painter().layout_no_wrap(s.to_string(), font.clone(), TEXT))
        .collect();
    let w: f32 = galleys.iter().map(|g| g.size().x + pad.x * 2.0).sum::<f32>() + 6.0;
    let h = galleys.first().map(|g| g.size().y).unwrap_or(14.0) + pad.y * 2.0 + 6.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(255), SURFACE_2, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
    let mut x = rect.left() + 3.0;
    let mut changed = false;
    for (i, g) in galleys.into_iter().enumerate() {
        let iw = g.size().x + pad.x * 2.0;
        let r = egui::Rect::from_min_size(egui::pos2(x, rect.top() + 3.0), Vec2::new(iw, h - 6.0));
        let resp = ui.interact(r, ui.id().with(("seg", i, items[0])), Sense::click());
        let sel = *value == i;
        if sel {
            ui.painter().rect_filled(r, CornerRadius::same(255), Color32::from_rgb(240, 240, 242));
        } else if resp.hovered() {
            ui.painter().rect_filled(r, CornerRadius::same(255), SURFACE_3);
        }
        let color = if sel { Color32::from_rgb(12, 12, 14) } else { TEXT_DIM };
        let g2 = ui.painter().layout_no_wrap(items[i].to_string(), font.clone(), color);
        ui.painter().galley(r.center() - g2.size() / 2.0, g2, color);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !sel {
            *value = i;
            changed = true;
        }
        x += iw;
    }
    changed
}

/// Sıralı seçim çipi: seçiliyse yanında öncelik numarası
pub fn order_chip(ui: &mut Ui, text: &str, order: Option<usize>) -> Response {
    let selected = order.is_some();
    let font = fm(13.0);
    let color = if selected { Color32::from_rgb(12, 12, 14) } else { TEXT_DIM };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let extra = if selected { 22.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(galley.size() + Vec2::new(26.0 + extra, 14.0), Sense::click());
    let fill = if selected {
        Color32::from_rgb(240, 240, 242)
    } else if resp.hovered() {
        SURFACE_3
    } else {
        SURFACE_2
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(255),
        fill,
        if selected { Stroke::NONE } else { Stroke::new(1.0, BORDER) },
        egui::StrokeKind::Inside,
    );
    let tx = rect.left() + 13.0;
    ui.painter().galley(egui::pos2(tx, rect.center().y - galley.size().y / 2.0), galley, color);
    if let Some(n) = order {
        let c = egui::pos2(rect.right() - 16.0, rect.center().y);
        ui.painter().circle_filled(c, 9.0, Color32::from_rgb(14, 14, 16));
        ui.painter().text(c, egui::Align2::CENTER_CENTER, format!("{}", n + 1), fs(11.0), TEXT);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Kaydırıcı (sürükle ya da tıkla). Değişince true döner.
pub fn slider(ui: &mut Ui, value: &mut f32, min: f32, max: f32, step: f32, width: f32) -> bool {
    let size = Vec2::new(width, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let r = 8.0;
    let (x0, x1) = (rect.left() + r, rect.right() - r);
    let mut changed = false;
    if let Some(p) = resp.interact_pointer_pos() {
        if resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on() {
            let t = ((p.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
            let mut v = min + t * (max - min);
            v = (v / step).round() * step;
            v = v.clamp(min, max);
            if (v - *value).abs() > step * 0.01 {
                *value = v;
                changed = true;
            }
        }
    }
    let t = ((*value - min) / (max - min)).clamp(0.0, 1.0);
    let cy = rect.center().y;
    let track = egui::Rect::from_min_max(egui::pos2(x0, cy - 2.5), egui::pos2(x1, cy + 2.5));
    ui.painter().rect_filled(track, CornerRadius::same(255), Color32::from_rgb(52, 52, 58));
    let x = egui::lerp(x0..=x1, t);
    let dolu = egui::Rect::from_min_max(track.min, egui::pos2(x, track.max.y));
    ui.painter().rect_filled(dolu, CornerRadius::same(255), Color32::from_rgb(240, 240, 242));
    let knob = if resp.hovered() || resp.dragged() { r + 1.0 } else { r };
    ui.painter().circle_filled(egui::pos2(x, cy), knob, Color32::from_rgb(240, 240, 242));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    changed
}
