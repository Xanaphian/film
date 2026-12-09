//! TorBox API istemcisi (https://api.torbox.app ve https://search-api.torbox.app).

use crate::http::{Result, CLIENT};
use serde::Deserialize;
use serde_json::Value;

const API: &str = "https://api.torbox.app/v1/api";
const SEARCH_API: &str = "https://search-api.torbox.app";

#[derive(Clone)]
pub struct TorBox {
    key: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct TbFile {
    pub id: i64,
    pub name: String,
    pub short_name: String,
    pub size: u64,
    pub mimetype: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct TbTorrent {
    pub id: i64,
    pub hash: String,
    pub name: String,
    pub size: u64,
    pub progress: f64,
    pub download_state: String,
    pub download_finished: bool,
    pub download_present: bool,
    pub download_speed: u64,
    pub eta: i64,
    pub files: Vec<TbFile>,
}

impl TbTorrent {
    pub fn ready(&self) -> bool {
        self.download_present || self.download_finished
    }
}

/// TorBox arama API'sinin döndürdüğü torrent.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct SearchTorrent {
    pub hash: String,
    pub raw_title: String,
    pub title: String,
    pub magnet: Option<String>,
    pub last_known_seeders: Option<i64>,
    pub size: Option<u64>,
    pub tracker: Option<String>,
    pub cached: Option<bool>,
}

fn unwrap_envelope(v: Value) -> Result<Value> {
    if v.get("success").and_then(Value::as_bool) == Some(false) {
        let detail = v
            .get("detail")
            .and_then(Value::as_str)
            .unwrap_or("bilinmeyen hata");
        let err = v.get("error").and_then(Value::as_str).unwrap_or("");
        return Err(format!("TorBox: {detail} {err}").trim().to_string());
    }
    Ok(v.get("data").cloned().unwrap_or(Value::Null))
}

fn read(resp: reqwest::Result<reqwest::blocking::Response>) -> Result<Value> {
    let resp = resp.map_err(|e| format!("TorBox bağlantı hatası: {e}"))?;
    let status = resp.status();
    let text = resp.text().map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|_| {
        format!("TorBox HTTP {status}: {}", text.chars().take(200).collect::<String>())
    })?;
    unwrap_envelope(v)
}

impl TorBox {
    pub fn new(key: impl Into<String>) -> Self {
        Self { key: key.into() }
    }

    fn auth(&self) -> String {
        format!("Bearer {}", self.key.trim())
    }

    /// Hesap bilgisi (anahtar testi için).
    pub fn me(&self) -> Result<Value> {
        read(CLIENT.get(format!("{API}/user/me")).header("Authorization", self.auth()).send())
    }

    /// TorBox arama API'si: IMDb kimliğine göre torrent listesi (önbellek bilgisiyle).
    pub fn search_imdb(
        &self,
        imdb: &str,
        season: Option<u32>,
        episode: Option<u32>,
    ) -> Result<Vec<SearchTorrent>> {
        let mut q: Vec<(&str, String)> = vec![
            ("check_cache", "true".into()),
            ("metadata", "false".into()),
        ];
        if let Some(s) = season {
            q.push(("season", s.to_string()));
        }
        if let Some(e) = episode {
            q.push(("episode", e.to_string()));
        }
        let data = read(
            CLIENT
                .get(format!("{SEARCH_API}/torrents/imdb:{imdb}"))
                .header("Authorization", self.auth())
                .query(&q)
                .send(),
        )?;
        let list = data.get("torrents").cloned().unwrap_or(Value::Array(vec![]));
        serde_json::from_value(list).map_err(|e| format!("TorBox arama sonucu okunamadı: {e}"))
    }

    /// Verilen hash'lerden hangileri TorBox önbelleğinde (anında izlenebilir)?
    pub fn check_cached(&self, hashes: &[String]) -> Result<Vec<String>> {
        let mut cached = Vec::new();
        for chunk in hashes.chunks(50) {
            let data = read(
                CLIENT
                    .get(format!("{API}/torrents/checkcached"))
                    .header("Authorization", self.auth())
                    .query(&[("hash", chunk.join(",")), ("format", "list".into())])
                    .send(),
            )?;
            match data {
                Value::Array(items) => {
                    for it in items {
                        if let Some(h) = it.get("hash").and_then(Value::as_str) {
                            cached.push(h.to_lowercase());
                        }
                    }
                }
                Value::Object(map) => {
                    for (k, v) in map {
                        let h = v.get("hash").and_then(Value::as_str).unwrap_or(&k);
                        cached.push(h.to_lowercase());
                    }
                }
                _ => {}
            }
        }
        Ok(cached)
    }

    /// Magnet'i hesaba ekler, torrent kimliğini döndürür.
    /// Torrent zaten ekliyse listeden bulunur.
    pub fn add_magnet(&self, magnet: &str, hash: &str) -> Result<i64> {
        let form = reqwest::blocking::multipart::Form::new()
            .text("magnet", magnet.to_string())
            .text("seed", "3")
            .text("allow_zip", "false");
        let res = read(
            CLIENT
                .post(format!("{API}/torrents/createtorrent"))
                .header("Authorization", self.auth())
                .multipart(form)
                .send(),
        );
        match res {
            Ok(data) => {
                if let Some(id) = data.get("torrent_id").and_then(Value::as_i64) {
                    return Ok(id);
                }
                self.find_by_hash(hash)?
                    .map(|t| t.id)
                    .ok_or_else(|| "TorBox torrent kimliği döndürmedi".into())
            }
            Err(e) => match self.find_by_hash(hash) {
                Ok(Some(t)) => Ok(t.id),
                _ => Err(e),
            },
        }
    }

    pub fn find_by_hash(&self, hash: &str) -> Result<Option<TbTorrent>> {
        let h = hash.to_lowercase();
        Ok(self.my_list()?.into_iter().find(|t| t.hash.to_lowercase() == h))
    }

    pub fn my_list(&self) -> Result<Vec<TbTorrent>> {
        let data = read(
            CLIENT
                .get(format!("{API}/torrents/mylist"))
                .header("Authorization", self.auth())
                .query(&[("bypass_cache", "true")])
                .send(),
        )?;
        match data {
            Value::Null => Ok(vec![]),
            v => serde_json::from_value(v).map_err(|e| format!("Liste okunamadı: {e}")),
        }
    }

    pub fn torrent(&self, id: i64) -> Result<TbTorrent> {
        let data = read(
            CLIENT
                .get(format!("{API}/torrents/mylist"))
                .header("Authorization", self.auth())
                .query(&[("bypass_cache", "true".to_string()), ("id", id.to_string())])
                .send(),
        )?;
        let v = match data {
            Value::Array(mut a) if !a.is_empty() => a.remove(0),
            v => v,
        };
        serde_json::from_value(v).map_err(|e| format!("Torrent okunamadı: {e}"))
    }

    /// Dosya için doğrudan akış/indirme linki.
    pub fn stream_link(&self, torrent_id: i64, file_id: i64) -> Result<String> {
        let data = read(
            CLIENT
                .get(format!("{API}/torrents/requestdl"))
                .header("Authorization", self.auth())
                .query(&[
                    ("token", self.key.trim().to_string()),
                    ("torrent_id", torrent_id.to_string()),
                    ("file_id", file_id.to_string()),
                    ("zip_link", "false".into()),
                    ("redirect", "false".into()),
                ])
                .send(),
        )?;
        data.as_str()
            .map(str::to_string)
            .ok_or_else(|| "TorBox link döndürmedi".into())
    }
}
