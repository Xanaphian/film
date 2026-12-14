//! Katalog ve detay bilgisi: filmler/diziler için Cinemeta, anime için Kitsu
//! (ikisi de Stremio'nun herkese açık, anahtarsız meta servisleri).

use crate::http::{get_json, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Geliştirme/test için adresler ortam değişkeniyle değiştirilebilir.
fn env_or(key: &str, default: &'static str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Movie,
    Series,
    Anime,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::Movie => "movie",
            Kind::Series => "series",
            Kind::Anime => "anime",
        }
    }

    pub fn from_key(k: &str) -> Kind {
        match k {
            "series" => Kind::Series,
            "anime" => Kind::Anime,
            _ => Kind::Movie,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Movie => "Filmler",
            Kind::Series => "Diziler",
            Kind::Anime => "Anime",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preview {
    pub id: String,
    pub kind: Kind,
    /// Stremio tipi: movie / series / anime
    pub stype: String,
    pub name: String,
    pub poster: Option<String>,
    pub year: Option<String>,
    pub background: Option<String>,
    pub rating: Option<String>,
    pub description: Option<String>,
    /// Geçmişten açılan kayıtta bulunmaz
    #[serde(default)]
    pub genres: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Episode {
    pub season: u32,
    pub episode: u32,
    pub title: String,
    pub thumbnail: Option<String>,
    pub overview: Option<String>,
    /// Yayın anı ("2026-12-25T08:00:00.000Z"); kaynak vermiyorsa yok
    #[serde(default)]
    pub yayin: Option<String>,
    /// Kaynak arama için hedef
    pub target: Target,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Meta {
    pub preview: Preview,
    pub logo: Option<String>,
    pub description: String,
    pub rating: Option<String>,
    pub genres: Vec<String>,
    pub runtime: Option<String>,
    pub imdb_id: Option<String>,
    pub episodes: Vec<Episode>,
    /// Oyuncular (Cinemeta'dan; TMDB varsa oradan zenginleştirilir)
    pub cast: Vec<crate::tmdb::CastMember>,
    /// YouTube fragman kimliği
    pub trailer: Option<String>,
    pub tmdb_id: Option<u64>,
    pub country: Option<String>,
}

/// "Neyi izliyoruz?" Kaynak ve altyazı aramasında kullanılır.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Target {
    pub title: String,
    pub imdb: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    /// Anime için kitsu kimliği + bölüm (Torrentio yedeği)
    pub kitsu: Option<(String, u32)>,
    /// Türk yapımı: yalnızca Türkçe sesli kaynaklar, AI altyazı gerekmez
    pub turkish: bool,
    /// Elle seçilen ses dili (ISO 639-1): "tr" Türkçe dublaj, başka kod orijinal ses; yoksa ayardaki dil
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ses_dili: Option<String>,
}

impl Target {
    /// Yabancı yapım Türkçe dublajla mı izleniyor
    pub fn dublaj(&self) -> bool {
        !self.turkish && self.ses_dili.as_deref() == Some("tr")
    }
}

fn s(v: &Value, k: &str) -> Option<String> {
    match v.get(k)? {
        Value::String(x) if !x.is_empty() => Some(x.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn u(v: &Value, k: &str) -> Option<u32> {
    match v.get(k)? {
        Value::Number(n) => n.as_u64().map(|x| x as u32),
        Value::String(x) => x.parse().ok(),
        _ => None,
    }
}

fn str_list(v: &Value, k: &str) -> Vec<String> {
    v.get(k)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|g| g.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

fn base(kind: Kind) -> (String, &'static str) {
    let cinemeta = || env_or("TORBANK_CINEMETA", "https://v3-cinemeta.strem.io");
    match kind {
        Kind::Movie => (cinemeta(), "movie"),
        Kind::Series => (cinemeta(), "series"),
        Kind::Anime => (env_or("TORBANK_KITSU", "https://anime-kitsu.strem.fun"), "anime"),
    }
}

fn parse_previews(v: &Value, kind: Kind) -> Vec<Preview> {
    v.get("metas")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|m| {
                    Some(Preview {
                        id: s(m, "id")?,
                        kind,
                        stype: s(m, "type").unwrap_or_else(|| base(kind).1.to_string()),
                        name: s(m, "name")?,
                        poster: s(m, "poster"),
                        year: s(m, "releaseInfo").or_else(|| s(m, "year")),
                        background: s(m, "background"),
                        rating: s(m, "imdbRating"),
                        description: s(m, "description"),
                        genres: str_list(m, "genres"),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Bir satırın içerik kaynağı.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Src {
    /// En çok izlenenler / popüler
    Top,
    /// Şu an trend (anime)
    Trending,
    /// Türe göre (Cinemeta/Kitsu tür adı: "Sci-Fi", "Comedy"...)
    Genre(String),
    Search(String),
    /// TMDB: orijinal dili verilen popüler yapımlar (ör. "tr")
    Lang(String),
    /// Resmî kanallardan Türkçe dublajıyla izlenebilenler (yalnız sunucuda; server/dublaj.py)
    Dublaj,
    /// Bunların Hint, Pakistan, Tayland… dizileri
    DublajAsya,
}

fn skip_part(skip: usize) -> String {
    if skip == 0 {
        String::new()
    } else {
        format!("skip={skip}")
    }
}

fn extra(parts: &[String]) -> String {
    let p: Vec<&str> = parts.iter().map(String::as_str).filter(|x| !x.is_empty()).collect();
    if p.is_empty() {
        ".json".into()
    } else {
        format!("/{}.json", p.join("&"))
    }
}

/// Bir dilin TMDB'den şimdiye dek gelen yapımları (tekrarsız, sıralı).
#[derive(Clone, Default)]
struct DilListesi {
    liste: Vec<Preview>,
    /// Okunan son sayfa
    sayfa: usize,
    bitti: bool,
}

impl DilListesi {
    /// `skip`ten sonrasını verir, gerekirse yeni sayfalar okur. Afişsiz ve tekrar eden
    /// yapımlar elendiği için sayfa numarası `skip`ten hesaplanamaz.
    fn devami(&mut self, skip: usize, mut oku: impl FnMut(usize) -> Result<Option<Vec<Preview>>>) -> Result<Vec<Preview>> {
        while self.liste.len() <= skip && !self.bitti {
            match oku(self.sayfa + 1)? {
                Some(yeni) => {
                    self.sayfa += 1;
                    for p in yeni {
                        if !self.liste.iter().any(|e| e.id == p.id) {
                            self.liste.push(p);
                        }
                    }
                }
                None => self.bitti = true,
            }
        }
        Ok(self.liste.get(skip..).unwrap_or_default().to_vec())
    }
}

const DIL_SAYFA: usize = 50;
const DIL_OMUR: std::time::Duration = std::time::Duration::from_secs(3 * 3600);

fn dil_listesi(tv: bool, lang: &str, skip: usize) -> Result<Vec<Preview>> {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};
    use std::time::Instant;
    type Onbellek = HashMap<(bool, String), (Instant, DilListesi)>;
    static ONBELLEK: LazyLock<Mutex<Onbellek>> = LazyLock::new(Default::default);

    let anahtar = (tv, lang.to_string());
    let kilit = || ONBELLEK.lock().unwrap_or_else(|e| e.into_inner());
    // ağ beklenirken kilit tutulmaz
    let (zaman, mut l) = kilit().get(&anahtar).filter(|(z, _)| z.elapsed() < DIL_OMUR).cloned().unwrap_or_else(|| (Instant::now(), DilListesi::default()));
    let sayfa = l.sayfa;
    let sonuc = l.devami(skip, |s| if s > DIL_SAYFA { Ok(None) } else { crate::tmdb::discover_sayfa(tv, lang, s) });
    if l.sayfa > sayfa || l.bitti {
        let mut o = kilit();
        // aynı anda daha çok okuyan olduysa onunki kalsın
        if o.get(&anahtar).is_none_or(|(z, e)| z.elapsed() >= DIL_OMUR || e.sayfa <= l.sayfa) {
            o.insert(anahtar, (zaman, l));
        }
    }
    sonuc
}

/// Sayfalı katalog: `skip` o ana kadar yüklenmiş öğe sayısı.
/// Boş liste dönerse listenin sonuna gelinmiştir.
pub fn feed(kind: Kind, src: &Src, skip: usize) -> Result<Vec<Preview>> {
    if crate::uzak::etkin() {
        return crate::uzak::cagir("katalog/feed", json!({ "kind": kind, "src": src, "skip": skip }));
    }
    let (host, t) = base(kind);
    let url = match (kind, src) {
        (_, Src::Search(q)) => {
            if skip > 0 {
                return Ok(vec![]);
            }
            return catalog(kind, q);
        }
        (_, Src::Dublaj | Src::DublajAsya) => return Ok(vec![]),
        (_, Src::Lang(lang)) => {
            return dil_listesi(kind != Kind::Movie, lang, skip);
        }
        (Kind::Anime, Src::Trending) if skip == 0 => format!("{host}/catalog/anime/kitsu-anime-trending.json"),
        (Kind::Anime, Src::Trending | Src::Top) => {
            format!("{host}/catalog/anime/kitsu-anime-popular{}", extra(&[skip_part(skip)]))
        }
        (Kind::Anime, Src::Genre(g)) => format!(
            "{host}/catalog/anime/kitsu-anime-popular{}",
            extra(&[format!("genre={}", urlencoding::encode(g)), skip_part(skip)])
        ),
        (_, Src::Top | Src::Trending) => format!("{host}/catalog/{t}/top{}", extra(&[skip_part(skip)])),
        (_, Src::Genre(g)) => format!(
            "{host}/catalog/{t}/top{}",
            extra(&[format!("genre={}", urlencoding::encode(g)), skip_part(skip)])
        ),
    };
    Ok(parse_previews(&get_json(&url)?, kind))
}

/// Popüler liste ya da arama sonucu.
pub fn catalog(kind: Kind, query: &str) -> Result<Vec<Preview>> {
    if crate::uzak::etkin() {
        return crate::uzak::cagir("katalog/catalog", json!({ "kind": kind, "query": query }));
    }
    let (host, t) = base(kind);
    let q = query.trim();
    let url = match (kind, q.is_empty()) {
        (Kind::Anime, true) => format!("{host}/catalog/anime/kitsu-anime-trending.json"),
        (Kind::Anime, false) => format!(
            "{host}/catalog/anime/kitsu-anime-list/search={}.json",
            urlencoding::encode(q)
        ),
        (_, true) => format!("{host}/catalog/{t}/top.json"),
        (_, false) => format!("{host}/catalog/{t}/top/search={}.json", urlencoding::encode(q)),
    };
    Ok(parse_previews(&get_json(&url)?, kind))
}

/// "tmdb:movie:123" → Cinemeta'nın anladığı IMDb kimlikli önizleme.
fn resolve_tmdb(p: &Preview) -> Result<Preview> {
    let mut parts = p.id.splitn(3, ':').skip(1);
    let media = parts.next().unwrap_or("movie");
    let id: u64 = parts.next().and_then(|x| x.parse().ok()).ok_or("Geçersiz kimlik")?;
    let tv = media == "tv";
    let imdb = crate::tmdb::imdb_of(id, tv)?.ok_or("Bu yapımın IMDb kimliği yok, kaynak aranamıyor")?;
    Ok(Preview { id: imdb, stype: if tv { "series".into() } else { "movie".into() }, ..p.clone() })
}

pub fn meta(p: &Preview) -> Result<Meta> {
    if crate::uzak::etkin() {
        return crate::uzak::cagir("katalog/meta", json!({ "preview": p }));
    }
    if p.id.starts_with("tmdb:") {
        let resolved = resolve_tmdb(p)?;
        let mut m = meta(&resolved)?;
        // TMDB'den gelen orijinal isim ve Türkçe özet korunsun
        m.preview.name = p.name.clone();
        if let Some(d) = p.description.clone() {
            m.preview.description = Some(d.clone());
            m.description = d;
        }
        if m.tmdb_id.is_none() {
            m.tmdb_id = p.id.rsplit(':').next().and_then(|x| x.parse().ok());
        }
        return Ok(m);
    }
    let (host, _) = base(p.kind);
    // Kitsu eklentisi tüm anime detaylarını "anime" tipi altında sunar
    let stype = if p.kind == Kind::Anime { "anime" } else { p.stype.as_str() };
    let url = format!("{host}/meta/{stype}/{}.json", p.id);
    let v = get_json(&url)?;
    let m = v.get("meta").ok_or("Detay bulunamadı")?;

    let imdb_id = s(m, "imdb_id").or_else(|| {
        let id = s(m, "id")?;
        id.starts_with("tt").then_some(id)
    });
    let title = s(m, "name").unwrap_or_else(|| p.name.clone());

    let mut episodes = Vec::new();
    if let Some(videos) = m.get("videos").and_then(Value::as_array) {
        for vid in videos {
            let season = u(vid, "season").unwrap_or(1);
            let Some(episode) = u(vid, "episode").or_else(|| u(vid, "number")) else {
                continue;
            };
            let ep_title = s(vid, "name")
                .or_else(|| s(vid, "title"))
                .unwrap_or_else(|| format!("Bölüm {episode}"));
            let target = if p.kind == Kind::Anime {
                let kitsu_id = p.id.trim_start_matches("kitsu:").to_string();
                Target {
                    title: title.clone(),
                    imdb: s(vid, "imdb_id").or_else(|| imdb_id.clone()),
                    season: u(vid, "imdbSeason").or(Some(season)),
                    episode: u(vid, "imdbEpisode").or(Some(episode)),
                    kitsu: Some((kitsu_id, episode)),
                    turkish: false,
                    ses_dili: None,
                }
            } else {
                Target {
                    title: title.clone(),
                    imdb: imdb_id.clone(),
                    season: Some(season),
                    episode: Some(episode),
                    kitsu: None,
                    turkish: is_turkish_country(s(m, "country").as_deref()),
                    ses_dili: None,
                }
            };
            let overview = match vid.get("overview").or_else(|| vid.get("description")) {
                Some(Value::String(x)) if !x.is_empty() => Some(x.clone()),
                _ => None,
            };
            episodes.push(Episode {
                season,
                episode,
                title: ep_title,
                thumbnail: s(vid, "thumbnail"),
                overview,
                yayin: s(vid, "released").or_else(|| s(vid, "firstAired")),
                target,
            });
        }
    }
    episodes.sort_by_key(|e| (e.season == 0, e.season, e.episode));

    // Oyuncular: Cinemeta bazen TMDB fotoğraflı listeyi (credits_cast) verir, bazen sadece isimleri
    let mut cast: Vec<crate::tmdb::CastMember> = m
        .get("credits_cast")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .take(20)
                .filter_map(|c| {
                    Some(crate::tmdb::CastMember {
                        tmdb_id: c.get("id").and_then(Value::as_u64),
                        name: s(c, "name")?,
                        character: s(c, "character").unwrap_or_default(),
                        photo: crate::tmdb::img(s(c, "profile_path"), "w185"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    if cast.is_empty() {
        cast = str_list(m, "cast")
            .into_iter()
            .map(|name| crate::tmdb::CastMember { tmdb_id: None, name, character: String::new(), photo: None })
            .collect();
    }
    let trailer = m
        .get("trailers")
        .and_then(Value::as_array)
        .and_then(|a| a.iter().find_map(|t| s(t, "source")));
    let tmdb_id = m.get("moviedb_id").and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|x| x.parse().ok())));

    let mut genres = str_list(m, "genres");
    if genres.is_empty() {
        genres = str_list(m, "genre");
    }

    Ok(Meta {
        preview: Preview {
            poster: s(m, "poster").or_else(|| p.poster.clone()),
            year: s(m, "releaseInfo").or_else(|| p.year.clone()),
            name: title,
            background: s(m, "background").or_else(|| p.background.clone()),
            rating: s(m, "imdbRating").or_else(|| p.rating.clone()),
            description: s(m, "description").or_else(|| p.description.clone()),
            genres: genres.clone(),
            ..p.clone()
        },
        logo: s(m, "logo"),
        description: s(m, "description").unwrap_or_default(),
        rating: s(m, "imdbRating"),
        genres,
        runtime: s(m, "runtime"),
        imdb_id,
        episodes,
        cast,
        trailer,
        tmdb_id,
        country: s(m, "country"),
    })
}

/// Cinemeta "country" alanı Türkiye mi
pub fn is_turkish_country(c: Option<&str>) -> bool {
    c.map(|c| {
        let c = c.to_lowercase();
        c.contains("turkey") || c.contains("türkiye") || c.contains("turkiye")
    })
    .unwrap_or(false)
}

/// Film için kaynak hedefi.
pub fn movie_target(m: &Meta) -> Target {
    Target {
        title: m.preview.name.clone(),
        imdb: m.imdb_id.clone(),
        season: None,
        episode: None,
        kitsu: if m.preview.kind == Kind::Anime {
            Some((m.preview.id.trim_start_matches("kitsu:").to_string(), 1))
        } else {
            None
        },
        turkish: is_turkish_country(m.country.as_deref()),
        ses_dili: None,
    }
}

#[cfg(test)]
mod liste_testleri {
    use super::*;

    fn p(id: usize) -> Preview {
        Preview { id: id.to_string(), kind: Kind::Series, stype: "series".into(), name: id.to_string(), poster: None, year: None, background: None, rating: None, description: None, genres: vec![] }
    }

    /// Afişsizler elendiği için 19'luk, tekrarlı ve bomboş sayfalar listeyi erken bitirmemeli
    #[test]
    fn dil_listesi_eksik_sayfada_takilmaz() {
        let sayfalar: Vec<Vec<usize>> = vec![(0..19).collect(), (18..38).collect(), vec![], (40..60).collect()];
        let mut d = DilListesi::default();
        let mut gelen: Vec<String> = vec![];
        loop {
            let l = d.devami(gelen.len(), |s| Ok(sayfalar.get(s - 1).map(|v| v.iter().map(|i| p(*i)).collect()))).unwrap();
            if l.is_empty() {
                break;
            }
            gelen.extend(l.into_iter().map(|x| x.id));
        }
        assert_eq!(gelen, (0..38).chain(40..60).map(|i: usize| i.to_string()).collect::<Vec<_>>());
    }

    /// Ağ hatası listeyi bitmiş saymaz, sonraki istek kaldığı yerden sürer
    #[test]
    fn dil_listesi_hatadan_sonra_surer() {
        let mut d = DilListesi::default();
        assert!(d.devami(0, |_| Err("ağ".into())).is_err());
        assert_eq!(d.devami(0, |_| Ok(Some(vec![p(1)]))).unwrap().len(), 1);
    }
}
