//! Altyazılar: OpenSubtitles (Stremio v3 eklentisi, anahtarsız).
//! Ayrıca mpv, videonun içindeki gömülü altyazıları da otomatik gösterir.

use crate::catalog::Target;
use crate::http::{get_json, Result, CLIENT};
use serde_json::Value;
use std::path::PathBuf;

const OPENSUBS: &str = "https://opensubtitles-v3.strem.io";

#[derive(Debug, Clone)]
pub struct Sub {
    pub lang: String,
    pub url: String,
}

pub fn list(target: &Target) -> Result<Vec<Sub>> {
    let Some(imdb) = &target.imdb else { return Ok(vec![]) };
    let url = match (target.season, target.episode) {
        (Some(s), Some(e)) => format!("{OPENSUBS}/subtitles/series/{imdb}:{s}:{e}.json"),
        _ => format!("{OPENSUBS}/subtitles/movie/{imdb}.json"),
    };
    let v = get_json(&url)?;
    Ok(v.get("subtitles")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            Some(Sub {
                lang: s.get("lang")?.as_str()?.to_string(),
                url: s.get("url")?.as_str()?.to_string(),
            })
        })
        .collect())
}

/// Tercih edilen dillerden her biri için en fazla `per_lang` altyazı indirir.
pub fn download(target: &Target, langs: &[String], per_lang: usize) -> Result<Vec<PathBuf>> {
    let all = list(target)?;
    let dir = std::env::temp_dir().join("torbank-subs");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for lang in langs {
        let lang = lang.trim().to_lowercase();
        for (i, sub) in all.iter().filter(|s| s.lang.to_lowercase() == lang).take(per_lang).enumerate() {
            let Ok(resp) = CLIENT.get(&sub.url).send() else { continue };
            let Ok(bytes) = resp.bytes() else { continue };
            if bytes.is_empty() {
                continue;
            }
            let tag = target
                .imdb
                .clone()
                .unwrap_or_default()
                + &target.season.map(|s| format!("-s{s}")).unwrap_or_default()
                + &target.episode.map(|e| format!("e{e}")).unwrap_or_default();
            let path = dir.join(format!("{tag}.{lang}.{i}.srt"));
            if std::fs::write(&path, &bytes).is_ok() {
                out.push(path);
            }
        }
    }
    Ok(out)
}
