//! Yeni bölüm takvimi: kartların altındaki "Yeni bölüm 25 Aralık · 18.30" yazıları.
//!
//! Tarihler sunucudan gelir (server/takvim.py). Ekranda görünen dizilerin kimlikleri
//! kısa süre biriktirilip tek istekte sorulur; bilinmeyen tarih yazılmaz.

use crate::catalog::{Episode, Kind};
use crate::spor::{civil_from_days, now_unix, parse_utc, TR_OFFSET};
use once_cell::sync::Lazy;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const OMUR: Duration = Duration::from_secs(30 * 60);
/// Sunucu daha bilmiyorsa bu kadar sonra yeniden sorulur
const YENIDEN: Duration = Duration::from_secs(90);
const AYLAR: [&str; 12] =
    ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Sonraki {
    pub sezon: u32,
    pub bolum: u32,
    pub zaman: i64,
    /// false: kaynak yalnız günü biliyor
    pub saatli: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Cikan {
    pub sezon: u32,
    pub bolum: u32,
    /// bekliyor | iniyor | hazir
    pub durum: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Bilgi {
    /// devam | bitti | yakinda
    pub durum: String,
    pub toplam: Option<u32>,
    pub cikan: Option<u32>,
    pub sonraki: Option<Sonraki>,
    pub ilk_yayin: Option<String>,
    pub yeni: Option<Cikan>,
}

#[derive(Default)]
struct Depo {
    bilinen: HashMap<String, (Instant, Option<Bilgi>)>,
    sorulan: HashSet<String>,
    bekleyen: Vec<String>,
}

static DEPO: Lazy<Mutex<Depo>> = Lazy::new(Default::default);

/// "25 Aralık" ya da "25 Aralık · 18.30" (Türkiye saati); uzak bir yıldaysa yılı da yazılır
pub fn tarih(zaman: i64, saatli: bool) -> String {
    let yerel = zaman + if saatli { TR_OFFSET } else { 0 };
    let (y, a, g) = civil_from_days(yerel.div_euclid(86_400));
    let bugun = now_unix() + TR_OFFSET;
    let (by, ..) = civil_from_days(bugun.div_euclid(86_400));
    let ay = AYLAR[(a - 1) as usize];
    let gun = match yerel.div_euclid(86_400) - bugun.div_euclid(86_400) {
        0 => "bugün".to_string(),
        1 => "yarın".to_string(),
        n if y != by && n > 60 => format!("{g} {ay} {y}"),
        _ => format!("{g} {ay}"),
    };
    if saatli {
        let s = yerel.rem_euclid(86_400);
        format!("{gun} · {:02}.{:02}", s / 3600, s % 3600 / 60)
    } else {
        gun
    }
}

impl Bilgi {
    /// Daha hiç bölümü çıkmadı
    pub fn baslamadi(&self) -> bool {
        self.durum == "yakinda"
    }

    /// "Yeni bölüm 25 Aralık · 18.30" / "İlk bölüm 1 Ocak · 16.30" / "İlk yayın: Ocak 2027"
    pub fn gelecek(&self) -> Option<String> {
        // sorulduğundan beri günü geçtiyse eski tarih "gelecek" diye yazılmaz
        if let Some(s) = self.sonraki.as_ref().filter(|s| s.zaman > now_unix()) {
            let ad = match (self.baslamadi(), s.bolum) {
                (true, _) => "İlk bölüm",
                (_, 1) => "Yeni sezon",
                _ => "Yeni bölüm",
            };
            return Some(format!("{ad} {}", tarih(s.zaman, s.saatli)));
        }
        self.ilk_yayin.as_ref().filter(|_| self.baslamadi()).map(|i| format!("İlk yayın: {i}"))
    }

    /// Kartın altındaki yazı ve öne çıkarılsın mı. `hepsi`: tarihi olmayanda bölüm sayısı da yazılır.
    pub fn kart(&self, hepsi: bool) -> Option<(String, bool)> {
        if let Some(y) = self.yeni.as_ref().filter(|y| y.durum == "iniyor") {
            return Some((format!("{}. bölüm hazırlanıyor", y.bolum), true));
        }
        if let Some(g) = self.gelecek() {
            return Some((g, true));
        }
        let n = self.toplam.or(self.cikan).filter(|n| hepsi && *n > 0)?;
        Some((format!("{n} bölüm · {}", if self.durum == "bitti" { "Final" } else { "Devamı gelecek" }), false))
    }
}

/// Yapımın takvimi; bilinmiyorsa arkada sorulur, gelince ekran yenilenir.
pub fn bak(id: &str, kind: Kind, ctx: &egui::Context) -> Option<Bilgi> {
    let taninan = ["tt", "kitsu:", "tmdb:"].iter().any(|b| id.starts_with(b));
    if kind == Kind::Movie || !taninan || crate::backend::token().is_empty() {
        return None;
    }
    let mut d = DEPO.lock().unwrap_or_else(|e| e.into_inner());
    let (bilgi, taze) = match d.bilinen.get(id) {
        Some((t, b)) => (b.clone(), t.elapsed() < if b.is_some() { OMUR } else { YENIDEN }),
        None => (None, false),
    };
    if !taze && d.sorulan.insert(id.to_string()) {
        d.bekleyen.push(id.to_string());
        if d.bekleyen.len() == 1 {
            let ctx = ctx.clone();
            std::thread::spawn(move || sor(ctx));
        }
    }
    bilgi
}

fn sor(ctx: egui::Context) {
    // aynı anda görünen kartlar tek istekte gitsin
    std::thread::sleep(Duration::from_millis(250));
    let hepsi = std::mem::take(&mut DEPO.lock().unwrap_or_else(|e| e.into_inner()).bekleyen);
    for l in hepsi.chunks(100) {
        let mut gelen = crate::backend::takvim(l).unwrap_or_default();
        let mut d = DEPO.lock().unwrap_or_else(|e| e.into_inner());
        for id in l {
            d.sorulan.remove(id);
            // yanıt gelmediyse eldeki bilgi durur
            let b = gelen.remove(id).or_else(|| d.bilinen.remove(id).and_then(|x| x.1));
            d.bilinen.insert(id.clone(), (Instant::now(), b));
        }
        drop(d);
        ctx.request_repaint();
    }
}

/// Bölüm daha yayınlanmadıysa yayın tarihi ("25 Aralık · 18.30").
pub fn cikmadi(e: &Episode, anime: bool, b: Option<&Bilgi>) -> Option<String> {
    let s = b.and_then(|b| b.sonraki.as_ref()).filter(|s| anime && s.zaman > now_unix());
    // animede bölüm sırası AniList'ten: katalogdaki günler bir iki hafta kayabiliyor
    if let Some(s) = s.filter(|s| e.season == s.sezon) {
        return match e.episode.cmp(&s.bolum) {
            std::cmp::Ordering::Less => None,
            std::cmp::Ordering::Equal => Some(tarih(s.zaman, s.saatli)),
            std::cmp::Ordering::Greater => Some("Yakında".into()),
        };
    }
    let z = parse_utc(e.yayin.as_deref()?)?;
    (z > now_unix()).then(|| tarih(z, z % 86_400 != 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bilgi(durum: &str, bolum: u32, fark: i64) -> Bilgi {
        let sonraki = Some(Sonraki { sezon: 1, bolum, zaman: now_unix() + fark, saatli: true });
        Bilgi { durum: durum.into(), cikan: Some(12), sonraki, ..Default::default() }
    }

    #[test]
    fn kart_yazisi() {
        assert!(bilgi("devam", 13, 30 * 86_400).kart(false).unwrap().0.starts_with("Yeni bölüm "));
        assert!(bilgi("yakinda", 1, 30 * 86_400).kart(false).unwrap().0.starts_with("İlk bölüm "));
        // günü geçen tarih gelecek diye yazılmaz
        assert_eq!(bilgi("devam", 13, -60).kart(false), None);
        assert_eq!(bilgi("devam", 13, -60).kart(true), Some(("12 bölüm · Devamı gelecek".into(), false)));
        let b = Bilgi { durum: "bitti".into(), toplam: Some(25), ..Default::default() };
        assert_eq!(b.kart(true).unwrap().0, "25 bölüm · Final");
    }

    #[test]
    fn saat_turkiyeye_gore() {
        // 25 Aralık 21.30 UTC = 26 Aralık 00.30
        let z = parse_utc("2040-12-25T21:30:00Z").unwrap();
        assert_eq!(tarih(z, true), "26 Aralık 2040 · 00.30");
        assert_eq!(tarih(parse_utc("2040-12-25T00:00:00Z").unwrap(), false), "25 Aralık 2040");
    }
}
