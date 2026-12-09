//! "İzle" akışı: TorBox'a ekle → hazır olmasını bekle → doğru dosyayı seç →
//! akış linkini al → altyazıları indir → oynatıcıyı aç.

use crate::catalog::Target;
use crate::config::Config;
use crate::sources::Source;
use crate::torbox::{TbFile, TorBox};
use regex::Regex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const VIDEO_EXT: &[&str] = &["mkv", "mp4", "avi", "m2ts", "ts", "webm", "mov", "m4v", "wmv"];

pub fn is_video(name: &str) -> bool {
    let lower = name.to_lowercase();
    if lower.contains("sample") && !lower.contains("samples") {
        return false;
    }
    lower
        .rsplit('.')
        .next()
        .map(|e| VIDEO_EXT.contains(&e))
        .unwrap_or(false)
}

fn base_name(f: &TbFile) -> String {
    let n = if f.short_name.is_empty() { &f.name } else { &f.short_name };
    n.rsplit('/').next().unwrap_or(n).to_string()
}

/// Bölüm/film için en uygun dosyayı seç.
pub fn pick_file<'a>(files: &'a [TbFile], target: &Target, hint: Option<&str>) -> Option<&'a TbFile> {
    let videos: Vec<&TbFile> = files.iter().filter(|f| is_video(&f.name)).collect();
    let pool: Vec<&TbFile> = if videos.is_empty() { files.iter().collect() } else { videos };

    if let Some(h) = hint {
        let h = h.to_lowercase();
        if let Some(f) = pool.iter().find(|f| base_name(f).to_lowercase() == h) {
            return Some(f);
        }
    }

    if let Some(ep) = target.episode {
        let s = target.season.unwrap_or(1);
        let mut pats = vec![
            format!(r"(?i)s0*{s}[ ._-]*e0*{ep}(\D|$)"),
            format!(r"(?i)(\D|^)0*{s}x0*{ep}(\D|$)"),
        ];
        if target.kitsu.is_some() {
            let (_, aep) = target.kitsu.as_ref().unwrap();
            pats.push(format!(r"(?i)(e|ep|episode|-|\s)[ ._]*0*{aep}(v\d)?(\D|$)"));
            pats.push(format!(r"(?i)\[0*{aep}\]"));
        }
        for p in pats {
            let re = Regex::new(&p).ok()?;
            let mut hits: Vec<&&TbFile> = pool.iter().filter(|f| re.is_match(&base_name(f))).collect();
            hits.sort_by_key(|f| std::cmp::Reverse(f.size));
            if let Some(f) = hits.first() {
                return Some(f);
            }
        }
    }
    pool.into_iter().max_by_key(|f| f.size)
}

pub struct Outcome {
    pub url: String,
    pub player: Option<String>,
    pub note: String,
}

pub fn watch(
    tb: &TorBox,
    cfg: &Config,
    target: &Target,
    source: &Source,
    cancel: Arc<AtomicBool>,
    progress: impl Fn(String),
) -> Result<Outcome, String> {
    progress("TorBox'a ekleniyor…".into());
    let id = tb.add_magnet(&source.magnet(), &source.hash)?;

    let start = Instant::now();
    let torrent = loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("İptal edildi".into());
        }
        let t = tb.torrent(id)?;
        if t.ready() && !t.files.is_empty() {
            break t;
        }
        let pct = if t.progress <= 1.0 { t.progress * 100.0 } else { t.progress };
        progress(format!(
            "TorBox hazırlıyor: {} %{:.0} · {}/s (önbellekte değildi, ilk kez indiriliyor)",
            t.download_state,
            pct,
            crate::sources::human_size(t.download_speed)
        ));
        if start.elapsed() > Duration::from_secs(60 * 60) {
            return Err("TorBox 1 saatte hazırlayamadı; daha fazla seed'li bir kaynak deneyin.".into());
        }
        std::thread::sleep(Duration::from_secs(3));
    };

    let file = pick_file(&torrent.files, target, source.filename.as_deref())
        .ok_or("Torrentte oynatılabilir dosya yok")?;
    progress(format!("Akış linki alınıyor: {}", base_name(file)));
    let url = tb.stream_link(id, file.id)?;

    progress("Altyazılar indiriliyor…".into());
    let (subs, sub_note) = match crate::subs::download(target, &cfg.sub_langs, 2) {
        Ok(s) if s.is_empty() => (s, "harici altyazı bulunamadı (gömülü altyazılar yine de görünür)".to_string()),
        Ok(s) => {
            let n = s.len();
            (s, format!("{n} altyazı eklendi"))
        }
        Err(e) => (vec![], format!("altyazı alınamadı: {e}")),
    };

    let title = match (target.season, target.episode) {
        (Some(s), Some(e)) => format!("{} S{s:02}E{e:02}", target.title),
        _ => target.title.clone(),
    };
    progress("Oynatıcı açılıyor…".into());
    match crate::player::play(&cfg.player, &url, &title, &subs, &cfg.sub_langs) {
        Ok(p) => Ok(Outcome { url, player: Some(p), note: sub_note }),
        Err(e) => Ok(Outcome { url, player: None, note: format!("{e} · {sub_note}") }),
    }
}

/// Kütüphaneden doğrudan bir dosyayı oynat.
pub fn play_file(tb: &TorBox, cfg: &Config, torrent_id: i64, file: &TbFile) -> Result<Outcome, String> {
    let url = tb.stream_link(torrent_id, file.id)?;
    match crate::player::play(&cfg.player, &url, &base_name(file), &[], &cfg.sub_langs) {
        Ok(p) => Ok(Outcome { url, player: Some(p), note: String::new() }),
        Err(e) => Ok(Outcome { url, player: None, note: e }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(id: i64, name: &str, size: u64) -> TbFile {
        TbFile { id, name: name.into(), short_name: name.into(), size, mimetype: None }
    }

    #[test]
    fn picks_episode() {
        let files = vec![
            f(0, "Show.S01E01.1080p.mkv", 900),
            f(1, "Show.S01E02.1080p.mkv", 800),
            f(2, "Show.S01E10.1080p.mkv", 950),
            f(3, "sample.mkv", 10),
        ];
        let t = Target { season: Some(1), episode: Some(2), ..Default::default() };
        assert_eq!(pick_file(&files, &t, None).unwrap().id, 1);
        let t = Target { season: Some(1), episode: Some(1), ..Default::default() };
        assert_eq!(pick_file(&files, &t, None).unwrap().id, 0);
    }

    #[test]
    fn picks_largest_for_movie() {
        let files = vec![f(0, "Movie.mkv", 50_000), f(1, "Movie.srt", 10), f(2, "Extras.mkv", 900)];
        assert_eq!(pick_file(&files, &Target::default(), None).unwrap().id, 0);
    }

    #[test]
    fn picks_anime_episode() {
        let files = vec![
            f(0, "[Group] Anime - 04 [1080p].mkv", 500),
            f(1, "[Group] Anime - 05 [1080p].mkv", 400),
        ];
        let t = Target { season: Some(1), episode: Some(5), kitsu: Some(("1".into(), 5)), ..Default::default() };
        assert_eq!(pick_file(&files, &t, None).unwrap().id, 1);
    }
}
