//! TorBox API istemcisi (https://api.torbox.app ve https://search-api.torbox.app).

use crate::http::{Result, CLIENT};
use serde::{Deserialize, Serialize};
use serde_json::json;
use serde_json::Value;

const API: &str = "https://api.torbox.app/v1/api";
const SEARCH_API: &str = "https://search-api.torbox.app";

#[derive(Clone)]
pub struct TorBox {
    key: String,
}

/// TorBox bazı alanları null, ondalıklı ya da metin olarak gönderebiliyor;
/// tek bir garip alan yüzünden bütün kütüphane "okunamadı" olmasın.
mod lenient {
    use serde::{Deserialize, Deserializer};
    use serde_json::Value;

    fn num(v: &Value) -> Option<f64> {
        match v {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().parse().ok(),
            Value::Bool(b) => Some(*b as u8 as f64),
            _ => None,
        }
    }
    pub fn u64<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
        Ok(num(&Value::deserialize(d)?).map(|x| x.max(0.0) as u64).unwrap_or(0))
    }
    pub fn i64<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
        Ok(num(&Value::deserialize(d)?).map(|x| x as i64).unwrap_or(0))
    }
    pub fn f64<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        Ok(num(&Value::deserialize(d)?).unwrap_or(0.0))
    }
    pub fn bool<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
        Ok(match Value::deserialize(d)? {
            Value::Bool(b) => b,
            v => num(&v).map(|x| x != 0.0).unwrap_or(false),
        })
    }
    pub fn string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
        Ok(match Value::deserialize(d)? {
            Value::String(s) => s,
            Value::Null => String::new(),
            v => v.to_string(),
        })
    }
    pub fn vec<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
        Ok(match Value::deserialize(d)? {
            Value::Array(a) => a.into_iter().filter_map(|x| serde_json::from_value(x).ok()).collect(),
            _ => vec![],
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TbFile {
    #[serde(deserialize_with = "lenient::i64")]
    pub id: i64,
    #[serde(deserialize_with = "lenient::string")]
    pub name: String,
    #[serde(deserialize_with = "lenient::string")]
    pub short_name: String,
    #[serde(deserialize_with = "lenient::u64")]
    pub size: u64,
    pub mimetype: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TbTorrent {
    #[serde(deserialize_with = "lenient::i64")]
    pub id: i64,
    #[serde(deserialize_with = "lenient::string")]
    pub hash: String,
    #[serde(deserialize_with = "lenient::string")]
    pub name: String,
    #[serde(deserialize_with = "lenient::u64")]
    pub size: u64,
    #[serde(deserialize_with = "lenient::f64")]
    pub progress: f64,
    #[serde(deserialize_with = "lenient::string")]
    pub download_state: String,
    #[serde(deserialize_with = "lenient::bool")]
    pub download_finished: bool,
    #[serde(deserialize_with = "lenient::bool")]
    pub download_present: bool,
    #[serde(deserialize_with = "lenient::u64")]
    pub download_speed: u64,
    #[serde(deserialize_with = "lenient::i64")]
    pub eta: i64,
    #[serde(deserialize_with = "lenient::vec")]
    pub files: Vec<TbFile>,
    #[serde(deserialize_with = "lenient::string")]
    pub created_at: String,
    /// İndirme başarısız olduysa nedeni (bağlantıdan indirmede)
    pub error: Option<String>,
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

    /// Ortak (sunucudaki) hesap mı kullanılıyor?
    pub fn shared(&self) -> bool {
        self.key.trim().is_empty()
    }

    /// Anahtar boşsa (kullanıcı kendi anahtarını girmediyse) TorBox işleri
    /// sunucudaki ortak hesapla yapılır; anahtar uygulamada bulunmaz.
    fn uzak(&self) -> bool {
        crate::uzak::etkin() && self.key.trim().is_empty()
    }

    fn auth(&self) -> String {
        format!("Bearer {}", self.key.trim())
    }

    /// Hesap bilgisi (anahtar testi için).
    pub fn me(&self) -> Result<Value> {
        if self.uzak() {
            return crate::uzak::cagir("torbox/me", json!({}));
        }
        read(CLIENT.get(format!("{API}/user/me")).header("Authorization", self.auth()).send())
    }

    /// TorBox arama API'si: IMDb kimliğine göre torrent listesi (önbellek bilgisiyle).
    pub fn search_imdb(
        &self,
        imdb: &str,
        season: Option<u32>,
        episode: Option<u32>,
    ) -> Result<Vec<SearchTorrent>> {
        if self.uzak() {
            return Err("TorBox araması sunucuda yapılır".into());
        }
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
        if self.uzak() {
            return crate::uzak::cagir("torbox/check_cached", json!({ "hashes": hashes }));
        }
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
        if self.uzak() {
            return crate::uzak::cagir("torbox/add_magnet", json!({ "magnet": magnet, "hash": hash }));
        }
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
        if self.uzak() {
            return crate::uzak::cagir("torbox/find_by_hash", json!({ "hash": hash }));
        }
        let h = hash.to_lowercase();
        Ok(self.my_list()?.into_iter().find(|t| t.hash.to_lowercase() == h))
    }

    pub fn my_list(&self) -> Result<Vec<TbTorrent>> {
        if self.uzak() {
            return crate::uzak::cagir("torbox/my_list", json!({}));
        }
        let data = read(
            CLIENT
                .get(format!("{API}/torrents/mylist"))
                .header("Authorization", self.auth())
                .query(&[("bypass_cache", "true")])
                .send(),
        )?;
        match data {
            Value::Array(items) => {
                let mut list: Vec<TbTorrent> = items.into_iter().filter_map(|x| serde_json::from_value(x).ok()).collect();
                list.sort_by(|a, b| b.created_at.cmp(&a.created_at));
                Ok(list)
            }
            Value::Object(_) => Ok(serde_json::from_value(data).into_iter().collect()),
            _ => Ok(vec![]),
        }
    }

    pub fn torrent(&self, id: i64) -> Result<TbTorrent> {
        if self.uzak() {
            return crate::uzak::cagir("torbox/torrent", json!({ "id": id }));
        }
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
        if self.uzak() {
            return crate::uzak::cagir("torbox/stream_link", json!({ "torrent_id": torrent_id, "file_id": file_id }));
        }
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

    // ------------------------------------------------ bağlantıdan indirme

    /// İnternetteki bir dosyayı TorBox'a indirtir, indirme kimliğini döndürür.
    pub fn web_ekle(&self, link: &str) -> Result<i64> {
        if self.uzak() {
            return crate::uzak::cagir("torbox/web_ekle", json!({ "link": link }));
        }
        let data = read(
            CLIENT
                .post(format!("{API}/webdl/createwebdownload"))
                .header("Authorization", self.auth())
                .multipart(reqwest::blocking::multipart::Form::new().text("link", link.to_string()))
                .send(),
        )?;
        ["webdownload_id", "webdl_id", "web_id", "id"]
            .iter()
            .find_map(|k| data.get(k).and_then(Value::as_i64))
            .ok_or_else(|| "TorBox indirme kimliği döndürmedi".into())
    }

    /// Bağlantıdan indirmenin durumu ve dosyaları
    pub fn web_durum(&self, id: i64) -> Result<TbTorrent> {
        if self.uzak() {
            return crate::uzak::cagir("torbox/web_durum", json!({ "id": id }));
        }
        let data = read(
            CLIENT
                .get(format!("{API}/webdl/mylist"))
                .header("Authorization", self.auth())
                .query(&[("bypass_cache", "true".to_string()), ("id", id.to_string())])
                .send(),
        )?;
        let v = match data {
            Value::Array(mut a) if !a.is_empty() => a.remove(0),
            v => v,
        };
        if !v.is_object() {
            return Err("İndirme TorBox'ta bulunamadı".into());
        }
        serde_json::from_value(v).map_err(|e| format!("İndirme okunamadı: {e}"))
    }

    pub fn web_link(&self, id: i64, file_id: i64) -> Result<String> {
        if self.uzak() {
            return crate::uzak::cagir("torbox/web_link", json!({ "id": id, "file_id": file_id }));
        }
        let data = read(
            CLIENT
                .get(format!("{API}/webdl/requestdl"))
                .header("Authorization", self.auth())
                .query(&[
                    ("token", self.key.trim().to_string()),
                    ("web_id", id.to_string()),
                    ("file_id", file_id.to_string()),
                    ("redirect", "false".into()),
                ])
                .send(),
        )?;
        data.as_str().map(str::to_string).ok_or_else(|| "TorBox link döndürmedi".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tolerant_torrent_parse() {
        let v = serde_json::json!({"id": 5, "hash": "ab", "name": null, "size": 1.5e9, "progress": 1, "eta": 0.0,
            "download_speed": null, "download_present": true, "files": [{"id": 1, "name": "a.mkv", "size": "10"}, {"id": "x"}]});
        let t: TbTorrent = serde_json::from_value(v).unwrap();
        assert_eq!(t.size, 1_500_000_000);
        assert!(t.ready());
        assert_eq!(t.files.len(), 2);
        assert_eq!(t.files[0].size, 10);
    }
}
