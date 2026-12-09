//! Cihazda tutulan küçük tercihler: öğrenilen orijinal isimler ve izleme
//! zevki (hangi türleri izliyor). Ana sayfadaki tür satırlarının sırası buna göre
//! belirlenir. Hesap sistemi gelince bu bilgiler sunucudaki profille eşitlenebilir.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Local {
    /// katalog kimliği → orijinal isim
    pub titles: HashMap<String, String>,
    /// tür adı (Cinemeta/Kitsu) → izleme sayısı
    pub taste: HashMap<String, u32>,
}

fn path() -> Option<PathBuf> {
    directories::ProjectDirs::from("app", "torbank", "torbank").map(|d| d.data_dir().join("local.json"))
}

impl Local {
    pub fn load() -> Self {
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = path() {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            if let Ok(s) = serde_json::to_string(self) {
                let _ = std::fs::write(p, s);
            }
        }
    }

    pub fn title<'a>(&'a self, id: &str, fallback: &'a str) -> &'a str {
        self.titles.get(id).map(String::as_str).unwrap_or(fallback)
    }

    pub fn learn_title(&mut self, id: &str, title: &str) {
        if self.titles.get(id).map(String::as_str) != Some(title) {
            self.titles.insert(id.to_string(), title.to_string());
            self.save();
        }
    }

    pub fn add_taste(&mut self, genres: &[String]) {
        for g in genres {
            *self.taste.entry(g.clone()).or_insert(0) += 1;
        }
        self.save();
    }

    pub fn taste_of(&self, genre: &str) -> u32 {
        self.taste.get(genre).copied().unwrap_or(0)
    }
}
