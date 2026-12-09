//! Katalog ve detay bilgisi: filmler/diziler için Cinemeta, anime için Kitsu
//! (ikisi de Stremio'nun herkese açık, anahtarsız meta servisleri).

use crate::http::{get_json, Result};
use serde_json::Value;

const CINEMETA: &str = "https://v3-cinemeta.strem.io";
const KITSU: &str = "https://anime-kitsu.strem.fun";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Movie,
    Series,
    Anime,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Movie => "Filmler",
            Kind::Series => "Diziler",
            Kind::Anime => "Anime",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Preview {
    pub id: String,
    pub kind: Kind,
    /// Stremio tipi: movie / series / anime
    pub stype: String,
    pub name: String,
    pub poster: Option<String>,
    pub year: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Episode {
    pub season: u32,
    pub episode: u32,
    pub title: String,
    /// Kaynak arama için hedef
    pub target: Target,
}

#[derive(Debug, Clone)]
pub struct Meta {
    pub preview: Preview,
    pub description: String,
    pub rating: Option<String>,
    pub genres: Vec<String>,
    pub runtime: Option<String>,
    pub imdb_id: Option<String>,
    pub episodes: Vec<Episode>,
}

/// "Neyi izliyoruz?" Kaynak ve altyazı aramasında kullanılır.
#[derive(Debug, Clone, Default)]
pub struct Target {
    pub title: String,
    pub imdb: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    /// Anime için kitsu kimliği + bölüm (Torrentio yedeği)
    pub kitsu: Option<(String, u32)>,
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

fn base(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Movie => (CINEMETA, "movie"),
        Kind::Series => (CINEMETA, "series"),
        Kind::Anime => (KITSU, "anime"),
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
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Popüler liste ya da arama sonucu.
pub fn catalog(kind: Kind, query: &str) -> Result<Vec<Preview>> {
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

pub fn meta(p: &Preview) -> Result<Meta> {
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
                }
            } else {
                Target {
                    title: title.clone(),
                    imdb: imdb_id.clone(),
                    season: Some(season),
                    episode: Some(episode),
                    kitsu: None,
                }
            };
            episodes.push(Episode { season, episode, title: ep_title, target });
        }
    }
    episodes.sort_by_key(|e| (e.season == 0, e.season, e.episode));

    let genres = m
        .get("genres")
        .or_else(|| m.get("genre"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|g| g.as_str().map(String::from)).collect())
        .unwrap_or_default();

    Ok(Meta {
        preview: Preview {
            poster: s(m, "poster").or_else(|| p.poster.clone()),
            year: s(m, "releaseInfo").or_else(|| p.year.clone()),
            name: title,
            ..p.clone()
        },
        description: s(m, "description").unwrap_or_default(),
        rating: s(m, "imdbRating"),
        genres,
        runtime: s(m, "runtime"),
        imdb_id,
        episodes,
    })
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
    }
}
