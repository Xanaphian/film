//! TMDB (themoviedb.org): oyuncular, oyuncu sayfaları, yorumlar, fragman,
//! orijinal isimler ve Türk yapımları. Ortak anahtar yalnızca sunucuda durur
//! (TMDB_API_KEY); uygulama bu işleri sunucu çekirdeğine sorar. Kullanıcı
//! Ayarlar'dan kendi anahtarını girerse doğrudan TMDB'ye gidilir.

use crate::catalog::{Kind, Preview};
use crate::http::{Result, CLIENT};
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::RwLock;

const API: &str = "https://api.themoviedb.org/3";
pub const IMG: &str = "https://image.tmdb.org/t/p";

static KEY: Lazy<RwLock<String>> = Lazy::new(|| RwLock::new(String::new()));

/// Kullanıcının girdiği anahtar (uygulamada) ya da sunucunun anahtarı (çekirdekte).
pub fn set_key(key: &str) {
    if let Ok(mut w) = KEY.write() {
        *w = key.trim().to_string();
    }
}

fn own_key() -> bool {
    KEY.read().map(|k| !k.is_empty()).unwrap_or(false)
}

/// Uygulamada anahtar yoksa TMDB işleri sunucuda yapılır.
fn uzak() -> bool {
    crate::uzak::etkin() && !own_key()
}

pub fn enabled() -> bool {
    crate::uzak::etkin() || own_key()
}

fn get(path: &str, query: &[(&str, String)]) -> Result<Value> {
    let key = KEY.read().map(|k| k.clone()).unwrap_or_default();
    if key.is_empty() {
        return Err("TMDB anahtarı yok".into());
    }
    let mut req = CLIENT.get(format!("{API}{path}")).query(query);
    // v4 "okuma erişim jetonu" uzun bir JWT'dir; v3 anahtarı 32 karakter
    if key.len() > 40 {
        req = req.header("Authorization", format!("Bearer {key}"));
    } else {
        req = req.query(&[("api_key", key.as_str())]);
    }
    let resp = req.send().map_err(|e| format!("TMDB: {e}"))?;
    let status = resp.status();
    let v: Value = resp.json().map_err(|e| format!("TMDB: {e}"))?;
    if !status.is_success() {
        let msg = v.get("status_message").and_then(Value::as_str).unwrap_or("hata");
        return Err(format!("TMDB HTTP {status}: {msg}"));
    }
    Ok(v)
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).filter(|x| !x.is_empty()).map(String::from)
}

pub fn img(path: Option<String>, size: &str) -> Option<String> {
    path.map(|p| format!("{IMG}/{size}{p}"))
}

/// Latin alfabeli dillerde orijinal isim gösterilir (ör. "Dağ II"),
/// Japonca/Korece gibi dillerde okunabilir isim kalır.
pub fn prefer_original(lang: &str) -> bool {
    matches!(
        lang,
        "tr" | "en" | "es" | "fr" | "de" | "it" | "pt" | "nl" | "sv" | "da" | "no" | "nb" | "fi" | "pl" | "cs" | "ro" | "hu"
            | "hr" | "sr" | "sl" | "sk" | "ca" | "is" | "et" | "lv" | "lt" | "id" | "ms" | "tl" | "az"
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CastMember {
    pub tmdb_id: Option<u64>,
    pub name: String,
    pub character: String,
    pub photo: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Review {
    pub author: String,
    pub rating: Option<f32>,
    pub content: String,
    pub url: Option<String>,
    pub date: String,
    #[serde(deserialize_with = "crate::http::sabit::tek")]
    pub source: crate::http::Sabit,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Extras {
    pub original_title: Option<String>,
    pub original_language: String,
    pub overview_tr: Option<String>,
    pub vote: Option<f32>,
    pub cast: Vec<CastMember>,
    pub trailer: Option<String>,
    pub reviews: Vec<Review>,
    /// Türkiye'deki adı ("Esrarengiz Kasaba")
    #[serde(default)]
    pub ad_tr: Option<String>,
    /// Türkiye'de abonelikle izlenebildiği platformlar (TMDB, veri JustWatch'tan)
    #[serde(default)]
    pub nerede: Vec<String>,
}

/// TMDB "watch/providers" yanıtından Türkiye'deki abonelik ve ücretsiz platformlar.
fn platformlar(v: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let Some(tr) = v.pointer("/watch~1providers/results/TR") else { return out };
    for tur in ["flatrate", "free", "ads"] {
        for p in tr.get(tur).and_then(Value::as_array).into_iter().flatten() {
            if let Some(ad) = s(p, "provider_name") {
                // "Netflix Standard with Ads", "HBO Max Amazon Channel" aynı platformun türevleri
                if !out.iter().any(|o| ad.starts_with(o.as_str())) {
                    out.push(ad);
                }
            }
        }
    }
    out.truncate(5);
    out
}

impl Extras {
    /// Ekranda gösterilecek isim (orijinal dil Latin alfabeliyse orijinal isim).
    pub fn display_title(&self) -> Option<String> {
        self.original_title.clone().filter(|_| prefer_original(&self.original_language))
    }
}

/// IMDb kimliğinden TMDB kimliği.
pub fn find_imdb(imdb: &str, tv: bool) -> Result<Option<u64>> {
    if uzak() {
        return crate::uzak::cagir("tmdb/find_imdb", json!({ "imdb": imdb, "tv": tv }));
    }
    let v = get(&format!("/find/{imdb}"), &[("external_source", "imdb_id".into())])?;
    let key = if tv { "tv_results" } else { "movie_results" };
    let other = if tv { "movie_results" } else { "tv_results" };
    let pick = |k: &str| v.get(k).and_then(Value::as_array).and_then(|a| a.first()).and_then(|x| x.get("id")).and_then(Value::as_u64);
    Ok(pick(key).or_else(|| pick(other)))
}

/// IMDb kimliği (kaynak/altyazı aramaları IMDb kimliğiyle çalışır).
pub fn imdb_of(tmdb_id: u64, tv: bool) -> Result<Option<String>> {
    if uzak() {
        return crate::uzak::cagir("tmdb/imdb_of", json!({ "id": tmdb_id, "tv": tv }));
    }
    let t = if tv { "tv" } else { "movie" };
    let v = get(&format!("/{t}/{tmdb_id}/external_ids"), &[])?;
    Ok(s(&v, "imdb_id"))
}

fn pick_trailer(videos: &Value) -> Option<String> {
    let list: Vec<&Value> = videos
        .get("results")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter(|v| v.get("site").and_then(Value::as_str) == Some("YouTube")).collect())
        .unwrap_or_default();
    let typ = |v: &Value, t: &str| v.get("type").and_then(Value::as_str) == Some(t);
    let official = |v: &Value| v.get("official").and_then(Value::as_bool).unwrap_or(false);
    let lang = |v: &Value, l: &str| v.get("iso_639_1").and_then(Value::as_str) == Some(l);
    let order: [&dyn Fn(&Value) -> bool; 5] = [
        &|v| typ(v, "Trailer") && lang(v, "tr"),
        &|v| typ(v, "Trailer") && official(v),
        &|v| typ(v, "Trailer"),
        &|v| typ(v, "Teaser"),
        &|_| true,
    ];
    order.iter().find_map(|f| list.iter().find(|v| f(v)).and_then(|v| s(v, "key")))
}

/// Detay sayfası ekleri: oyuncular, fragman, yorumlar, orijinal isim.
pub fn extras(tmdb_id: u64, tv: bool) -> Result<Extras> {
    if uzak() {
        return crate::uzak::cagir("tmdb/extras", json!({ "id": tmdb_id, "tv": tv }));
    }
    let t = if tv { "tv" } else { "movie" };
    let v = get(
        &format!("/{t}/{tmdb_id}"),
        &[
            ("language", "tr-TR".into()),
            ("append_to_response", "credits,videos,watch/providers".into()),
            ("include_video_language", "tr,en,null".into()),
        ],
    )?;
    let cast = v
        .pointer("/credits/cast")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .take(20)
                .filter_map(|c| {
                    Some(CastMember {
                        tmdb_id: c.get("id").and_then(Value::as_u64),
                        name: s(c, "name")?,
                        character: s(c, "character").unwrap_or_default(),
                        photo: img(s(c, "profile_path"), "w185"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let trailer = v.get("videos").and_then(pick_trailer);
    let reviews = get(&format!("/{t}/{tmdb_id}/reviews"), &[]).map(|r| parse_reviews(&r)).unwrap_or_default();
    Ok(Extras {
        original_title: s(&v, if tv { "original_name" } else { "original_title" }),
        original_language: s(&v, "original_language").unwrap_or_default(),
        overview_tr: s(&v, "overview"),
        vote: v.get("vote_average").and_then(Value::as_f64).map(|x| x as f32).filter(|x| *x > 0.0),
        cast,
        trailer,
        reviews,
        ad_tr: s(&v, if tv { "name" } else { "title" }),
        nerede: platformlar(&v),
    })
}

fn parse_reviews(v: &Value) -> Vec<Review> {
    v.get("results")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .take(12)
                .filter_map(|r| {
                    Some(Review {
                        author: s(r, "author").unwrap_or_else(|| "Anonim".into()),
                        rating: r.pointer("/author_details/rating").and_then(Value::as_f64).map(|x| x as f32),
                        content: s(r, "content")?,
                        url: s(r, "url"),
                        date: s(r, "created_at").map(|d| d.chars().take(10).collect()).unwrap_or_default(),
                        source: "TMDB",
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Person {
    pub id: u64,
    pub name: String,
    pub photo: Option<String>,
    pub known_for: String,
}

pub fn search_person(q: &str) -> Result<Vec<Person>> {
    if uzak() {
        return crate::uzak::cagir("tmdb/search_person", json!({ "q": q }));
    }
    let v = get("/search/person", &[("query", q.to_string()), ("language", "tr-TR".into())])?;
    Ok(v.get("results")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    let known: Vec<String> = p
                        .get("known_for")
                        .and_then(Value::as_array)
                        .map(|k| k.iter().filter_map(|x| s(x, "title").or_else(|| s(x, "name"))).take(2).collect())
                        .unwrap_or_default();
                    Some(Person {
                        id: p.get("id").and_then(Value::as_u64)?,
                        name: s(p, "name")?,
                        photo: img(s(p, "profile_path"), "w185"),
                        known_for: known.join(", "),
                    })
                })
                .filter(|p| p.photo.is_some() || !p.known_for.is_empty())
                .take(20)
                .collect()
        })
        .unwrap_or_default())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonPage {
    pub name: String,
    pub photo: Option<String>,
    pub bio: String,
    pub born: String,
    pub credits: Vec<Preview>,
}

/// TMDB sonucundan önizleme. Kimlik "tmdb:movie:123" biçiminde; detay açılınca
/// IMDb kimliğine çevrilir.
pub fn preview_of(x: &Value, media: &str) -> Option<Preview> {
    let id = x.get("id").and_then(Value::as_u64)?;
    let tv = media == "tv";
    let lang = s(x, "original_language").unwrap_or_default();
    let localized = s(x, if tv { "name" } else { "title" });
    let original = s(x, if tv { "original_name" } else { "original_title" });
    let name = if prefer_original(&lang) { original.clone().or(localized.clone()) } else { localized.clone().or(original.clone()) }?;
    let date = s(x, if tv { "first_air_date" } else { "release_date" }).unwrap_or_default();
    let is_anime = tv && lang == "ja" && x.get("genre_ids").and_then(Value::as_array).is_some_and(|g| g.iter().any(|v| v.as_u64() == Some(16)));
    Some(Preview {
        id: format!("tmdb:{media}:{id}"),
        kind: if is_anime { Kind::Series } else if tv { Kind::Series } else { Kind::Movie },
        stype: if tv { "series".into() } else { "movie".into() },
        name,
        poster: img(s(x, "poster_path"), "w342"),
        year: (date.len() >= 4).then(|| date[..4].to_string()),
        background: img(s(x, "backdrop_path"), "w1280"),
        rating: x.get("vote_average").and_then(Value::as_f64).filter(|v| *v > 0.0).map(|v| format!("{v:.1}")),
        description: s(x, "overview"),
        genres: vec![],
    })
}

pub fn person(id: u64) -> Result<PersonPage> {
    if uzak() {
        return crate::uzak::cagir("tmdb/person", json!({ "id": id }));
    }
    let v = get(&format!("/person/{id}"), &[("language", "tr-TR".into()), ("append_to_response", "combined_credits".into())])?;
    let mut bio = s(&v, "biography").unwrap_or_default();
    if bio.is_empty() {
        if let Ok(en) = get(&format!("/person/{id}"), &[]) {
            bio = s(&en, "biography").unwrap_or_default();
        }
    }
    let mut credits: Vec<(f64, Preview)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for c in v.pointer("/combined_credits/cast").and_then(Value::as_array).into_iter().flatten() {
        let media = c.get("media_type").and_then(Value::as_str).unwrap_or("movie");
        // talk-show / haber / gerçeklik programlarını ele
        let skip = c
            .get("genre_ids")
            .and_then(Value::as_array)
            .is_some_and(|g| g.iter().any(|x| matches!(x.as_u64(), Some(10767) | Some(10763) | Some(10764))));
        if skip || c.get("poster_path").is_none_or(Value::is_null) {
            continue;
        }
        let Some(p) = preview_of(c, media) else { continue };
        if !seen.insert(p.id.clone()) {
            continue;
        }
        let votes = c.get("vote_count").and_then(Value::as_f64).unwrap_or(0.0);
        let pop = c.get("popularity").and_then(Value::as_f64).unwrap_or(0.0);
        credits.push((votes + pop * 10.0, p));
    }
    credits.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let born = [s(&v, "birthday"), s(&v, "place_of_birth")].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    Ok(PersonPage {
        name: s(&v, "name").unwrap_or_default(),
        photo: img(s(&v, "profile_path"), "w342"),
        bio,
        born,
        credits: credits.into_iter().map(|(_, p)| p).collect(),
    })
}

/// Belirli dildeki popüler yapımlar (ör. Türk dizileri). `page` 1'den başlar.
#[cfg(feature = "sunucu")]
pub fn discover(tv: bool, lang: &str, page: usize) -> Result<Vec<Preview>> {
    Ok(discover_sayfa(tv, lang, page)?.unwrap_or_default())
}

/// `discover` gibi, ama liste bittiyse None (sayfadakilerin hepsi afişsizse boş liste).
pub fn discover_sayfa(tv: bool, lang: &str, page: usize) -> Result<Option<Vec<Preview>>> {
    if uzak() {
        let l: Vec<Preview> = crate::uzak::cagir("tmdb/discover", json!({ "tv": tv, "lang": lang, "page": page }))?;
        return Ok((!l.is_empty()).then_some(l));
    }
    let t = if tv { "tv" } else { "movie" };
    let mut q = vec![
        ("with_original_language", lang.to_string()),
        ("sort_by", "popularity.desc".to_string()),
        ("language", "tr-TR".to_string()),
        ("page", page.to_string()),
    ];
    if tv {
        // talk-show, haber, gerçeklik programları olmasın
        q.push(("without_genres", "10767,10763,10764".into()));
    } else {
        q.push(("vote_count.gte", "20".into()));
    }
    let v = get(&format!("/discover/{t}"), &q)?;
    Ok(v.get("results")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .map(|a| a.iter().filter_map(|x| preview_of(x, t)).filter(|p| p.poster.is_some()).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turkiyedeki_platformlar() {
        let v = serde_json::json!({"watch/providers": {"results": {"TR": {"flatrate": [{"provider_name": "Netflix"}, {"provider_name": "Netflix Standard with Ads"}, {"provider_name": "Disney Plus"}], "rent": [{"provider_name": "Apple TV"}]}}}});
        assert_eq!(platformlar(&v), ["Netflix", "Disney Plus"]);
        assert!(platformlar(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn original_title_rules() {
        assert!(prefer_original("tr"));
        assert!(!prefer_original("ja"));
        let x = serde_json::json!({"id": 1, "original_language": "tr", "title": "The Mountain II", "original_title": "Dağ II", "release_date": "2016-11-04"});
        let p = preview_of(&x, "movie").unwrap();
        assert_eq!(p.name, "Dağ II");
        assert_eq!(p.year.as_deref(), Some("2016"));
        assert_eq!(p.id, "tmdb:movie:1");
    }

    #[test]
    fn trailer_prefers_turkish_then_official() {
        let v = serde_json::json!({"results": [
            {"site": "YouTube", "type": "Teaser", "key": "t"},
            {"site": "YouTube", "type": "Trailer", "official": true, "iso_639_1": "en", "key": "en"},
            {"site": "YouTube", "type": "Trailer", "iso_639_1": "tr", "key": "tr"}
        ]});
        assert_eq!(pick_trailer(&v).as_deref(), Some("tr"));
    }
}
