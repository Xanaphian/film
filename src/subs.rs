//! Altyazılar: OpenSubtitles (Stremio v3 eklentisi, anahtarsız).
//! Ayrıca mpv, videonun içindeki gömülü altyazıları da otomatik gösterir.

use crate::catalog::Target;
use crate::http::{get_json, Result, CLIENT};
use serde_json::Value;
use std::path::PathBuf;

fn opensubs_base() -> String {
    std::env::var("TORBANK_OPENSUBS").unwrap_or_else(|_| "https://opensubtitles-v3.strem.io".to_string())
}

#[derive(Debug, Clone)]
pub struct Sub {
    pub lang: String,
    pub url: String,
}

pub fn list(target: &Target) -> Result<Vec<Sub>> {
    let Some(imdb) = &target.imdb else { return Ok(vec![]) };
    let base = opensubs_base();
    let url = match (target.season, target.episode) {
        (Some(s), Some(e)) => format!("{base}/subtitles/series/{imdb}:{s}:{e}.json"),
        _ => format!("{base}/subtitles/movie/{imdb}.json"),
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
            let text = fix_encoding(&bytes, &lang);
            if std::fs::write(&path, text.as_bytes()).is_ok() {
                out.push(path);
            }
        }
    }
    Ok(out)
}

/// Bozuk karakter işaretleri: UTF-8 baytları cp1252 sanılıp tekrar UTF-8'e
/// çevrilince "Ã¼", "ÅŸ", "Ä±" gibi diziler oluşur.
fn looks_mojibake(s: &str) -> bool {
    let marks = s.matches("Ã").count() + s.matches("Å").count() + s.matches("Ä").count();
    marks > 0 && marks * 200 > s.chars().count().max(1)
}

/// cp1252 olarak geri kodlayıp UTF-8 olarak okumayı dener (çift kodlamayı geri alır).
fn undo_double_utf8(s: &str) -> Option<String> {
    let (bytes, _, had_errors) = encoding_rs::WINDOWS_1252.encode(s);
    if had_errors {
        // cp1252'de tanımsız baytlar (0x81, 0x8D...) için Latin-1 dene
        let latin1: Option<Vec<u8>> = s.chars().map(|c| u8::try_from(c as u32).ok()).collect();
        return latin1.and_then(|b| String::from_utf8(b).ok());
    }
    String::from_utf8(bytes.into_owned()).ok()
}

/// Altyazı dosyasını her durumda düzgün UTF-8 metne çevirir.
pub fn fix_encoding(bytes: &[u8], lang: &str) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        let enc = if bytes[0] == 0xFF { encoding_rs::UTF_16LE } else { encoding_rs::UTF_16BE };
        return enc.decode(&bytes[2..]).0.into_owned();
    }
    let mut text = match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => {
            let enc = match lang {
                "tur" | "tr" => encoding_rs::WINDOWS_1254,
                "rus" | "ru" | "bul" | "ukr" => encoding_rs::WINDOWS_1251,
                "gre" | "ell" | "el" => encoding_rs::WINDOWS_1253,
                "ara" | "ar" => encoding_rs::WINDOWS_1256,
                "heb" | "he" => encoding_rs::WINDOWS_1255,
                "pol" | "cze" | "ces" | "hun" | "rum" | "ron" | "hrv" | "slv" | "slo" => {
                    encoding_rs::WINDOWS_1250
                }
                _ => encoding_rs::WINDOWS_1252,
            };
            enc.decode(bytes).0.into_owned()
        }
    };
    for _ in 0..2 {
        if !looks_mojibake(&text) {
            break;
        }
        match undo_double_utf8(&text) {
            Some(fixed) => text = fixed,
            None => break,
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixes_double_encoded_turkish() {
        let bad = "YÃ¼zÃ¼nÃ¼ bile gÃ¶rmemiÅŸtin.";
        assert_eq!(fix_encoding(bad.as_bytes(), "tur"), "Yüzünü bile görmemiştin.");
    }

    #[test]
    fn decodes_cp1254() {
        let (b, _, _) = encoding_rs::WINDOWS_1254.encode("Işık ğüşöç İ");
        assert_eq!(fix_encoding(&b, "tur"), "Işık ğüşöç İ");
    }

    #[test]
    fn keeps_good_utf8() {
        let s = "Güzel bir gün geçirdik, yarın görüşürüz. Ä";
        assert_eq!(fix_encoding(s.as_bytes(), "tur"), s);
    }
}
