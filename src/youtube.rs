//! YouTube'daki resmi yayınlar (özellikle Türk dizileri ve filmleri) için arama.
//!
//! Arama ve oynatma Watch Naphian sunucusunda yt-dlp ile yapılır; görüntü ve ses
//! sunucudan akar (YouTube adresleri isteyen IP'ye bağlı olduğu için).

use crate::catalog::Target;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub channel: String,
    pub duration: u64,
    pub views: u64,
}

impl Video {
    pub fn duration_label(&self) -> String {
        let (h, m) = (self.duration / 3600, self.duration % 3600 / 60);
        if h > 0 {
            format!("{h} sa {m} dk")
        } else {
            format!("{m} dk")
        }
    }
}

/// YouTube araması Watch Naphian sunucusunda yapılır (yt-dlp sunucuda çalışır,
/// bilgisayarda/telefonda konsol penceresi açılmaz).
fn run_search(query: &str, n: u32) -> Result<Vec<Video>, String> {
    let v = crate::backend::youtube_search(query, n)?;
    Ok(parse_entries(&v))
}

pub fn parse_entries(v: &Value) -> Vec<Video> {
    v.get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            Some(Video {
                id: e.get("id")?.as_str()?.to_string(),
                title: e.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
                channel: e
                    .get("channel")
                    .or_else(|| e.get("uploader"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                duration: e.get("duration").and_then(Value::as_f64).unwrap_or(0.0) as u64,
                views: e.get("view_count").and_then(Value::as_u64).unwrap_or(0),
            })
        })
        .collect()
}

fn norm(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'ı' => 'i',
            'ğ' => 'g',
            'ü' => 'u',
            'ş' => 's',
            'ö' => 'o',
            'ç' => 'c',
            'â' => 'a',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Bir videonun aranan bölüm/film olup olmadığına karar verir.
pub fn matches(v: &Video, title: &str, episode: Option<u32>) -> bool {
    let t = norm(&v.title);
    let name = norm(title);
    if name.is_empty() || !t.contains(&name) {
        return false;
    }
    // Fragman, kamera arkası, kısa sahneler değil
    let bad = ["fragman", "trailer", "kamera arkasi", "tanitim", "ozet", "sahne", "klip", "shorts", "reaction"];
    if bad.iter().any(|b| t.split(' ').any(|w| w == *b) || t.contains(&format!(" {b}"))) {
        return false;
    }
    match episode {
        Some(ep) => {
            let w: Vec<&str> = t.split(' ').collect();
            let n = ep.to_string();
            let hit = w.windows(2).any(|p| {
                (p[0] == n && p[1].starts_with("bolum")) || (p[0].starts_with("bolum") && p[1] == n) || p[0] == format!("{n}bolum")
            });
            v.duration >= 15 * 60 && hit
        }
        None => v.duration >= 55 * 60,
    }
}

/// Hedef için YouTube'daki tam bölüm/film yayınları. `abs_episode` Türk dizilerindeki
/// gibi sezonlar boyunca süren bölüm numarasıdır.
pub fn find(target: &Target, abs_episode: Option<u32>, year: Option<&str>) -> Result<Vec<Video>, String> {
    let ep = abs_episode.or(target.episode);
    let queries: Vec<String> = match ep {
        Some(e) => vec![format!("{} {e}. Bölüm", target.title)],
        None => {
            let y = year.map(|y| format!(" {y}")).unwrap_or_default();
            vec![format!("{}{y} tek parça film", target.title), format!("{}{y} full film", target.title)]
        }
    };
    let mut out: Vec<Video> = Vec::new();
    for q in queries {
        for v in run_search(&q, 8)? {
            if matches(&v, &target.title, ep) && !out.iter().any(|o| o.id == v.id) {
                out.push(v);
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    // Resmi kanal genelde en çok izlenen
    out.sort_by_key(|v| std::cmp::Reverse(v.views));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vid(title: &str, dur: u64) -> Video {
        Video { id: "x".into(), title: title.into(), channel: String::new(), duration: dur, views: 0 }
    }

    #[test]
    fn matches_turkish_episode_titles() {
        assert!(matches(&vid("Poyraz Karayel 12. Bölüm - Full Bölüm", 7000), "Poyraz Karayel", Some(12)));
        assert!(!matches(&vid("Poyraz Karayel 12. Bölüm Fragmanı", 90), "Poyraz Karayel", Some(12)));
        assert!(!matches(&vid("Poyraz Karayel 13. Bölüm", 7000), "Poyraz Karayel", Some(12)));
        assert!(!matches(&vid("Poyraz Karayel 112. Bölüm", 7000), "Poyraz Karayel", Some(12)));
        assert!(matches(&vid("Eşkıya Dünyaya Hükümdar Olmaz 5. Bölüm", 6000), "Eşkıya Dünyaya Hükümdar Olmaz", Some(5)));
        assert!(matches(&vid("Ayla | Tek Parça Film (Yerli Film)", 7200), "Ayla", None));
        assert!(!matches(&vid("Ayla fragman", 120), "Ayla", None));
    }

    #[test]
    fn parses_flat_playlist() {
        let v = serde_json::json!({"entries":[{"id":"abc","title":"T","channel":"C","duration":3600.0,"view_count":5}]});
        let e = parse_entries(&v);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].duration, 3600);
    }
}
