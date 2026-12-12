//! İzleme geçmişi: "Kaldığın yerden devam et" için konum ve kaynak bilgisi.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Entry {
    /// Film/bölüm anahtarı (ör. tt123:1:2)
    pub key: String,
    /// Katalogdaki kimlik (detay sayfasını açmak için)
    pub meta_id: String,
    pub kind: String,
    pub stype: String,
    pub title: String,
    pub poster: Option<String>,
    pub background: Option<String>,
    pub imdb: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub kitsu: Option<(String, u32)>,
    pub hash: String,
    pub source_title: String,
    pub filename: Option<String>,
    /// Seçilen ses dili ("tr" dublaj, başka kod orijinal); devam ederken aynı ses açılsın
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ses_dili: Option<String>,
    pub position: f64,
    pub duration: f64,
    /// UNIX zaman damgası (saniye)
    pub updated: u64,
}

impl Entry {
    pub fn progress(&self) -> f32 {
        if self.duration > 0.0 {
            (self.position / self.duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }

    /// Aynı dizinin bölümlerinde ortak olan ad
    pub fn yapim(&self) -> &str {
        if self.meta_id.is_empty() { &self.key } else { &self.meta_id }
    }

    pub fn finished(&self) -> bool {
        self.duration > 0.0 && (self.duration - self.position < 180.0 || self.progress() > 0.94)
    }

    pub fn remaining_label(&self) -> String {
        let left = ((self.duration - self.position).max(0.0) / 60.0).round() as u64;
        let ep = match (self.season, self.episode) {
            (Some(s), Some(e)) => format!("S{s} · B{e} · "),
            _ => String::new(),
        };
        if self.duration <= 0.0 {
            format!("{ep}Devam et")
        } else if left >= 60 {
            format!("{ep}{} sa {} dk kaldı", left / 60, left % 60)
        } else {
            format!("{ep}{left} dk kaldı")
        }
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn path() -> Option<PathBuf> {
    directories::ProjectDirs::from("app", "torbank", "torbank").map(|d| d.data_dir().join("history.json"))
}

pub fn load() -> Vec<Entry> {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(list: &[Entry]) {
    if let Some(p) = path() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string_pretty(list) {
            let _ = std::fs::write(p, s);
        }
    }
}

/// "Kaldığın yerden devam et": yapım başına yalnız son açılan bölüm (3. bölüme geçildiyse
/// yarım kalmış 2. bölüm durmaz); o da bittiyse hiç görünmez. Liste en yeniden eskiye.
pub fn devam(list: &[Entry]) -> Vec<Entry> {
    let mut gorulen = std::collections::HashSet::new();
    list.iter().filter(|e| gorulen.insert(e.yapim().to_string()) && !e.finished()).cloned().collect()
}

/// Kaydı ekler/günceller, en yeniler başta, en fazla 60 kayıt.
pub fn upsert(list: &mut Vec<Entry>, e: Entry) {
    list.retain(|x| x.key != e.key);
    list.insert(0, e);
    list.truncate(60);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devam_yapim_basina_tek() {
        let e = |m: &str, b: u32, p: f64| Entry { key: format!("{m}:1:{b}"), meta_id: m.into(), episode: Some(b), position: p, duration: 2800.0, ..Default::default() };
        // en yeni başta: a'nın 4'ü yarım, 3'ü çeyrekte; b'nin son bölümü bitmiş, öncekisi yarım
        let l = devam(&[e("a", 4, 60.0), e("a", 3, 700.0), e("b", 2, 2790.0), e("b", 1, 500.0), e("c", 1, 500.0)]);
        assert_eq!(l.iter().map(|x| x.key.as_str()).collect::<Vec<_>>(), ["a:1:4", "c:1:1"]);
    }
}
