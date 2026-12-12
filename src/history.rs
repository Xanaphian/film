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

/// Kaydı ekler/günceller, en yeniler başta, en fazla 60 kayıt.
pub fn upsert(list: &mut Vec<Entry>, e: Entry) {
    list.retain(|x| x.key != e.key);
    list.insert(0, e);
    list.truncate(60);
}
