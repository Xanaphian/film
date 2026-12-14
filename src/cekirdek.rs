//! naphian-cekirdek: Watch Naphian sunucu çekirdeği (VDS'te çalışır).
//!
//! Masaüstü uygulamasıyla AYNI modüller (katalog, TMDB, TorBox, kaynak bulma,
//! altyazı, intro geçme, spor) burada anahtarlarla yerel olarak çalışır; uygulama,
//! telefon, tablet ve TV istemcileri bu işleri sunucuya sorar.
//!
//! Yalnızca 127.0.0.1'i dinler. Kimlik doğrulamayı önündeki FastAPI sunucusu yapar
//! (`/api/cekirdek/<yol>` → burada `/cekirdek/<yol>`).
//!
//! Ortam: TORBOX_API_KEY (ortak TorBox hesabı), TMDB_API_KEY, CEKIRDEK_PORT (8081)

#![allow(dead_code)]

mod altyazi_esle;
mod altyazi_kaynak;
mod catalog;
mod dosya_sec;
mod icizler;
mod kardes;
mod http;
mod skip;
mod sources;
mod spor;
mod subs;
mod tmdb;
mod torbox;

/// Çekirdekte her iş yerel yapılır (uygulamadaki uzak.rs'in karşılığı).
mod uzak {
    use crate::http::Result;
    use serde::de::DeserializeOwned;
    use serde_json::Value;

    pub fn etkin() -> bool {
        false
    }
    pub fn cagir<T: DeserializeOwned>(_yol: &str, _girdi: Value) -> Result<T> {
        Err("çekirdek içinde uzak çağrı yapılmaz".into())
    }
    pub fn jeton() -> String {
        String::new()
    }
}

use catalog::{Kind, Preview, Src, Target};
use once_cell::sync::Lazy;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use torbox::TorBox;

pub(crate) static TB: Lazy<TorBox> = Lazy::new(|| TorBox::new(std::env::var("TORBOX_API_KEY").unwrap_or_default()));

/// Önbellek: aynı istek kısa süre içinde tekrar gelirse dış servise gidilmez.
static ONBELLEK: Lazy<Mutex<HashMap<String, (Instant, Value)>>> = Lazy::new(|| Mutex::new(HashMap::new()));

fn sure(yol: &str) -> Option<Duration> {
    let dk = |n: u64| Some(Duration::from_secs(n * 60));
    match yol {
        "katalog/feed" | "katalog/catalog" | "tmdb/discover" => dk(30),
        "katalog/meta" | "tmdb/extras" | "tmdb/person" | "tmdb/search_person" => dk(60),
        "tmdb/find_imdb" | "tmdb/imdb_of" | "atla/anime" => dk(24 * 60),
        "kaynak/bul" => dk(10),
        "altyazi/indir" => dk(60),
        "altyazi/oturan" => dk(20),
        "spor/takim" => Some(Duration::from_secs(25)),
        _ => None, // TorBox hesabıyla ilgili işler önbelleğe alınmaz
    }
}

fn arg<T: DeserializeOwned>(v: &Value, k: &str) -> Result<T, String> {
    serde_json::from_value(v.get(k).cloned().unwrap_or(Value::Null)).map_err(|e| format!("'{k}' okunamadı: {e}"))
}

fn ok<T: serde::Serialize>(r: http::Result<T>) -> Result<Value, String> {
    r.and_then(|x| serde_json::to_value(x).map_err(|e| e.to_string()))
}

/// TorBox hesabı ortak: saatte en çok bu kadar ekleme varken film sayfasında önden hazırlık
/// yapılır, gerçek izlemelere hep yer kalır.
const ONDEN_SAATLIK: usize = 45;
static EKLENEN: Lazy<Mutex<Vec<Instant>>> = Lazy::new(Default::default);
/// hash → (ne zaman, kimlik): önden hazırlanan kopya "İzle"ye basılınca yeniden eklenmez
static KIMLIK: Lazy<Mutex<HashMap<String, (Instant, i64)>>> = Lazy::new(Default::default);

pub(crate) fn magnet_ekle(magnet: &str, hash: &str, onden: bool) -> Result<i64, String> {
    let h = hash.to_lowercase();
    if let Some((t, id)) = KIMLIK.lock().ok().and_then(|m| m.get(&h).copied()) {
        if t.elapsed() < Duration::from_secs(15 * 60) {
            return Ok(id);
        }
    }
    if let Ok(mut l) = EKLENEN.lock() {
        l.retain(|t| t.elapsed() < Duration::from_secs(3600));
        if onden && l.len() >= ONDEN_SAATLIK {
            return Err("Önden hazırlık sınırı doldu".into());
        }
        l.push(Instant::now());
    }
    let id = TB.add_magnet(magnet, hash).map_err(|e| e.to_string())?;
    if let Ok(mut m) = KIMLIK.lock() {
        if m.len() > 2000 {
            m.clear();
        }
        m.insert(h, (Instant::now(), id));
    }
    Ok(id)
}

/// Kopya hesaptan silinmişse saklı kimliği unutulur, sonraki denemede yeniden eklenir
fn kimlik_unut(id: i64) {
    if let Ok(mut m) = KIMLIK.lock() {
        m.retain(|_, x| x.1 != id);
    }
}

/// Yalnız TorBox'ın video depoları okunur (uç başka adreslere istek attırmasın)
fn depo_adresi(g: &Value) -> Result<String, String> {
    let u: String = arg(g, "url")?;
    let sunucu = u.strip_prefix("https://").and_then(|x| x.split(['/', '?', '#']).next()).unwrap_or("");
    if [".tb-cdn.st", ".torbox.app"].iter().any(|s| sunucu.ends_with(s)) && !sunucu.contains(['@', ':', '\\']) {
        Ok(u)
    } else {
        Err("Bu adres okunamaz".into())
    }
}

fn isle(yol: &str, g: &Value) -> Result<Value, String> {
    match yol {
        "katalog/feed" => ok(catalog::feed(arg::<Kind>(g, "kind")?, &arg::<Src>(g, "src")?, arg(g, "skip")?)),
        "katalog/catalog" => ok(catalog::catalog(arg(g, "kind")?, &arg::<String>(g, "query")?)),
        "katalog/meta" => ok(catalog::meta(&arg::<Preview>(g, "preview")?)),

        "tmdb/find_imdb" => ok(tmdb::find_imdb(&arg::<String>(g, "imdb")?, arg(g, "tv")?)),
        "tmdb/imdb_of" => ok(tmdb::imdb_of(arg(g, "id")?, arg(g, "tv")?)),
        "tmdb/extras" => ok(tmdb::extras(arg(g, "id")?, arg(g, "tv")?)),
        "tmdb/search_person" => ok(tmdb::search_person(&arg::<String>(g, "q")?)),
        "tmdb/person" => ok(tmdb::person(arg(g, "id")?)),
        "tmdb/discover" => ok(tmdb::discover(arg(g, "tv")?, &arg::<String>(g, "lang")?, arg(g, "page")?)),

        "kaynak/bul" => ok(Ok(sources::find(&TB, &arg::<Target>(g, "target")?))),

        "torbox/me" => ok(TB.me()),
        "torbox/my_list" => ok(TB.my_list()),
        "torbox/check_cached" => ok(TB.check_cached(&arg::<Vec<String>>(g, "hashes")?)),
        "torbox/add_magnet" => {
            let magnet: String = arg(g, "magnet")?;
            if !magnet.starts_with("magnet:?") {
                return Err("Geçersiz magnet".into());
            }
            magnet_ekle(&magnet, &arg::<String>(g, "hash")?, g.get("on") == Some(&Value::Bool(true))).map(|id| json!(id))
        }
        "torbox/find_by_hash" => ok(TB.find_by_hash(&arg::<String>(g, "hash")?)),
        "torbox/torrent" => {
            let id = arg(g, "id")?;
            ok(TB.torrent(id)).inspect_err(|_| kimlik_unut(id))
        }
        "torbox/stream_link" => {
            let id = arg(g, "torrent_id")?;
            ok(TB.stream_link(id, arg(g, "file_id")?)).inspect_err(|_| kimlik_unut(id))
        }

        // Bağlantıdan indirme: kimin hangi indirmeye erişebildiğine server/app.py bakar
        "torbox/web_ekle" => {
            let link: String = arg(g, "link")?;
            if !(link.starts_with("https://") || link.starts_with("http://")) {
                return Err("Geçersiz bağlantı".into());
            }
            ok(TB.web_ekle(&link))
        }
        "torbox/web_durum" => ok(TB.web_durum(arg(g, "id")?)),
        "torbox/web_link" => ok(TB.web_link(arg(g, "id")?, arg(g, "file_id")?)),

        "altyazi/indir" => {
            let langs: Vec<String> = arg(g, "langs")?;
            let per: usize = arg::<usize>(g, "per_lang")?.min(5);
            ok(subs::fetch(&arg(g, "target")?, &langs[..langs.len().min(6)], per, &arg(g, "hint")?))
        }
        // Videonun içindeki altyazının zamanlarına oturan altyazılar (ses dinlenmez).
        // `null`: videoda altyazı yok ya da uyan Türkçe bulunamadı, eski yola kalır.
        "altyazi/oturan" => {
            let langs: Vec<String> = arg(g, "langs")?;
            let per: usize = arg::<usize>(g, "per_lang")?.min(5);
            let (target, hint): (Target, subs::VideoHint) = (arg(g, "target")?, arg(g, "hint")?);
            let c = kardes::cizelge(&depo_adresi(g)?, &target, hint.filename.as_deref().unwrap_or(""));
            ok(Ok(c.and_then(|c| subs::oturan(&c, &target, &langs[..langs.len().min(6)], per, &hint))))
        }
        // Gönderilen altyazılar videonun içindeki zamanlara uyuyor mu; kaymışsa düzeltilmişi
        "altyazi/oturt" => {
            let metinler: Vec<String> = arg(g, "altyazilar")?;
            let url = depo_adresi(g)?;
            let d = icizler::dosya(&url);
            let kardesin = kardes::bilinen(&url);
            let c = d.as_ref().and_then(|d| d.cizelge.as_ref()).or(kardesin.as_deref());
            let sonuc: Vec<Value> = c.map(|c| metinler.iter().take(12).map(|m| match icizler::oturt(c, m) {
                icizler::Oturma::Dogru(_) => json!({ "durum": "dogru" }),
                icizler::Oturma::Duzeldi { srt, .. } => json!({ "durum": "duzeldi", "srt": srt }),
                icizler::Oturma::Uymuyor => json!({ "durum": "uymuyor" }),
            }).collect()).unwrap_or_default();
            Ok(json!({ "var": c.is_some(), "turkce": d.as_ref().is_some_and(|d| d.turkce), "sonuc": sonuc }))
        }
        "atla/anime" => ok(Ok(skip::anime(&arg::<String>(g, "kitsu")?, arg(g, "episode")?))),
        "spor/takim" => ok(spor::fetch_idx(arg(g, "idx")?)),
        _ => Err(format!("Bilinmeyen uç: {yol}")),
    }
}

fn yanit(istek: tiny_http::Request, kod: u16, govde: Value) {
    let h = tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/json; charset=utf-8"[..]).unwrap();
    let _ = istek.respond(tiny_http::Response::from_string(govde.to_string()).with_status_code(kod).with_header(h));
}

fn hizmet(mut istek: tiny_http::Request) {
    let url = istek.url().to_string();
    let Some(yol) = url.strip_prefix("/cekirdek/").map(|y| y.split('?').next().unwrap_or("").to_string()) else {
        if url == "/saglik" {
            return yanit(istek, 200, json!({ "ok": true, "torbox": std::env::var("TORBOX_API_KEY").is_ok_and(|k| !k.is_empty()), "tmdb": tmdb::enabled() }));
        }
        return yanit(istek, 404, json!({ "error": "Bulunamadı" }));
    };
    let mut govde = String::new();
    if istek.as_reader().take(1 << 20).read_to_string(&mut govde).is_err() {
        return yanit(istek, 400, json!({ "error": "Gövde okunamadı" }));
    }
    let girdi: Value = serde_json::from_str(&govde).unwrap_or(json!({}));
    let anahtar = format!("{yol}|{girdi}");
    if let Some(s) = sure(&yol) {
        let hit = ONBELLEK.lock().ok().and_then(|m| m.get(&anahtar).filter(|(t, _)| t.elapsed() < s).map(|(_, v)| v.clone()));
        if let Some(v) = hit {
            return yanit(istek, 200, json!({ "sonuc": v }));
        }
    }
    let t0 = Instant::now();
    match isle(&yol, &girdi) {
        Ok(v) => {
            if sure(&yol).is_some() {
                if let Ok(mut m) = ONBELLEK.lock() {
                    if m.len() > 5000 {
                        m.clear();
                    }
                    m.insert(anahtar, (Instant::now(), v.clone()));
                }
            }
            eprintln!("{yol} {} ms", t0.elapsed().as_millis());
            yanit(istek, 200, json!({ "sonuc": v }));
        }
        Err(e) => {
            eprintln!("{yol} HATA {e}");
            yanit(istek, 502, json!({ "error": e }));
        }
    }
}

fn main() {
    let _ = dotenvy::dotenv();
    tmdb::set_key(&std::env::var("TMDB_API_KEY").unwrap_or_default());
    if std::env::var("TORBOX_API_KEY").map(|k| k.trim().is_empty()).unwrap_or(true) {
        eprintln!("UYARI: TORBOX_API_KEY yok; TorBox ve kaynak işleri çalışmaz");
    }
    if !tmdb::enabled() {
        eprintln!("UYARI: TMDB_API_KEY yok; oyuncu, yorum ve Türk yapımları çalışmaz");
    }
    let port: u16 = std::env::var("CEKIRDEK_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8081);
    let sunucu = Arc::new(tiny_http::Server::http(("127.0.0.1", port)).expect("port açılamadı"));
    eprintln!("naphian-cekirdek {} → 127.0.0.1:{port}", env!("CARGO_PKG_VERSION"));
    let isciler: Vec<_> = (0..16)
        .map(|_| {
            let s = sunucu.clone();
            std::thread::spawn(move || {
                for istek in s.incoming_requests() {
                    hizmet(istek);
                }
            })
        })
        .collect();
    for i in isciler {
        let _ = i.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Çekirdeğin gönderdiği JSON, uygulamada aynı tiplere geri okunabilmeli
    /// (`&'static str` alanları dahil).
    #[test]
    fn gidis_donus() {
        let (k, _) = sources::score_title("Film 2160p REMUX HDR Atmos");
        let s = sources::Source {
            hash: "ab".into(), title: "Film 2160p REMUX".into(), size: Some(5), seeders: None, cached: true,
            origin: "TorBox".into(), filename: None, score: k, tags: vec!["4K", "REMUX"], audio_tr: Some(true), sesler: vec![],
        };
        let v = serde_json::to_value((vec![s], vec!["uyarı".to_string()])).unwrap();
        let (geri, uy): (Vec<sources::Source>, Vec<String>) = serde_json::from_value(v).unwrap();
        assert_eq!(geri[0].tags, vec!["4K", "REMUX"]);
        assert_eq!(uy, vec!["uyarı"]);

        let seg = skip::Segment { kind: "op", start: 1.0, end: 90.0 };
        let g: Vec<skip::Segment> = serde_json::from_value(serde_json::to_value(vec![seg.clone()]).unwrap()).unwrap();
        assert_eq!(g[0], seg);

        let t = Target { title: "Ayla".into(), imdb: Some("tt1".into()), season: Some(1), episode: Some(2), kitsu: Some(("kitsu:1".into(), 3)), turkish: true, ses_dili: None };
        let g: Target = serde_json::from_value(serde_json::to_value(&t).unwrap()).unwrap();
        assert_eq!(g.kitsu, t.kitsu);

        let src = Src::Genre("Sci-Fi".into());
        assert_eq!(serde_json::from_value::<Src>(serde_json::to_value(&src).unwrap()).unwrap(), src);

        let tb: torbox::TbTorrent = serde_json::from_value(json!({"id": 7, "files": [{"id": 1, "name": "a.mkv", "size": 3}]})).unwrap();
        let g: torbox::TbTorrent = serde_json::from_value(serde_json::to_value(&tb).unwrap()).unwrap();
        assert_eq!(g.files[0].name, "a.mkv");
    }

    #[test]
    fn bilinmeyen_uc() {
        assert!(isle("yok/boyle", &json!({})).is_err());
        assert!(isle("torbox/add_magnet", &json!({"magnet": "http://kotu", "hash": "x"})).is_err());
    }
}
