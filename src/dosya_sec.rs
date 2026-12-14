//! Torrentin içinden oynatılacak dosyayı seçme (uygulama ve sunucu çekirdeği ortak).

use crate::catalog::Target;
use crate::torbox::TbFile;
use regex::Regex;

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

pub fn base_name(f: &TbFile) -> String {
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
        if let Some((_, aep)) = &target.kitsu {
            // Anime paketleri çoğunlukla mutlak numara kullanır ("One Piece - 0054").
            // IMDb sezon numarası (S04E07) farklı olduğundan mutlak numara önce denenir.
            let abs = vec![
                format!(r"(?i)(\se|\sep|episode|\s-|^)[ ._]*0*{aep}(v\d)?(\D|$)"),
                format!(r"(?i)\[0*{aep}(v\d)?\]"),
                format!(r"(?i)(e|ep|episode|-|\s)[ ._]*0*{aep}(v\d)?(\D|$)"),
            ];
            pats = abs.into_iter().chain(pats).collect();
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
