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

/// İzleme sırasında arayüze giden olaylar.
pub enum Event {
    Status(String),
    /// Oynatıcı açıldı
    Playing { player: String, url: String, note: String, ipc: Option<String>, embedded: bool },
    /// Konum / süre (saniye)
    Progress(f64, f64),
    /// Oynatıcıdaki tam ekran düğmesi
    Fullscreen(bool),
}

pub struct Outcome {
    pub url: String,
    pub player: Option<String>,
    pub note: String,
    pub position: Option<f64>,
    pub duration: Option<f64>,
    /// Seçilen dosya adı (devam ederken aynı dosyayı bulmak için)
    pub filename: Option<String>,
}

pub struct PlayOptions {
    pub wid: Option<i64>,
    pub start: Option<f64>,
}

pub fn watch(
    tb: &TorBox,
    cfg: &Config,
    target: &Target,
    source: &Source,
    opts: PlayOptions,
    cancel: Arc<AtomicBool>,
    emit: impl Fn(Event),
) -> Result<Outcome, String> {
    emit(Event::Status("TorBox'a ekleniyor…".into()));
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
        emit(Event::Status(format!(
            "TorBox hazırlıyor · %{:.0} · {}/s (önbellekte değildi, ilk kez indiriliyor)",
            pct,
            crate::sources::human_size(t.download_speed)
        )));
        if start.elapsed() > Duration::from_secs(60 * 60) {
            return Err("TorBox 1 saatte hazırlayamadı; daha fazla seed'li bir kaynak deneyin.".into());
        }
        std::thread::sleep(Duration::from_secs(3));
    };

    let file = pick_file(&torrent.files, target, source.filename.as_deref())
        .ok_or("Torrentte oynatılabilir dosya yok")?;
    let filename = base_name(file);
    emit(Event::Status(format!("Akış linki alınıyor · {filename}")));
    let url = tb.stream_link(id, file.id)?;

    emit(Event::Status("Altyazılar hazırlanıyor…".into()));
    let mut hint = crate::subs::VideoHint { filename: Some(filename.clone()), ..Default::default() };
    if let Some((h, size)) = crate::subs::moviehash(&url) {
        hint.hash = Some(h);
        hint.size = Some(size);
    }
    // "Türkçe (AI)" için İngilizce altyazı her zaman indirilsin
    let mut langs = cfg.sub_langs.clone();
    if !langs.iter().any(|l| l == "eng") {
        langs.push("eng".into());
    }
    let (subs, sub_note) = match crate::subs::download(target, &langs, 3, &hint) {
        Ok(s) if s.is_empty() => (s, "Harici altyazı yok, gömülü altyazılar kullanılabilir".to_string()),
        Ok(s) => {
            let n = s.len();
            (s, format!("{n} altyazı eklendi"))
        }
        Err(e) => (vec![], format!("Altyazı alınamadı: {e}")),
    };

    let title = match (target.season, target.episode) {
        (Some(s), Some(e)) => format!("{} · S{s:02}E{e:02}", target.title),
        _ => target.title.clone(),
    };
    let mut extra = Vec::new();
    if let Some((kitsu, ep)) = &target.kitsu {
        emit(Event::Status("İntro bilgisi alınıyor…".into()));
        if let Some(o) = crate::skip::to_opt(&crate::skip::anime(kitsu, *ep)) {
            extra.push(o);
        }
    }
    run_player(cfg, &url, &title, &subs, opts, cancel, &emit, sub_note, Some(filename), extra)
}

#[allow(clippy::too_many_arguments)]
fn run_player(
    cfg: &Config,
    url: &str,
    title: &str,
    subs: &[std::path::PathBuf],
    opts: PlayOptions,
    cancel: Arc<AtomicBool>,
    emit: &impl Fn(Event),
    note: String,
    filename: Option<String>,
    extra: Vec<String>,
) -> Result<Outcome, String> {
    emit(Event::Status("Oynatıcı açılıyor…".into()));
    let req = crate::player::PlayRequest {
        url,
        title,
        subs,
        langs: &cfg.sub_langs,
        start: opts.start,
        wid: if cfg.embed_player { opts.wid } else { None },
        extra: cfg.mpv_args().into_iter().chain(extra).collect(),
    };
    let mut run = match crate::player::play(&cfg.player, &req) {
        Ok(r) => r,
        Err(e) => {
            return Ok(Outcome {
                url: url.to_string(),
                player: None,
                note: e,
                position: None,
                duration: None,
                filename,
            })
        }
    };
    emit(Event::Playing {
        player: run.player.clone(),
        url: url.to_string(),
        note: note.clone(),
        ipc: run.ipc.clone(),
        embedded: req.wid.is_some(),
    });

    let (mut pos, mut dur) = (None, None);
    let mut fs = false;
    let mut tick: u32 = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = run.child.kill();
        }
        match run.child.try_wait() {
            Ok(Some(_)) | Err(_) => break,
            Ok(None) => {}
        }
        if let Some(ipc) = &run.ipc {
            let want_pos = tick % 6 == 0;
            let props: &[&str] = if want_pos {
                &["user-data/torbank/fs", "user-data/torbank/ai", "time-pos", "duration"]
            } else {
                &["user-data/torbank/fs", "user-data/torbank/ai"]
            };
            if let Some(v) = crate::player::query(ipc, props) {
                if v[1].map(|x| x > 0.5).unwrap_or(false) {
                    crate::player::command(ipc, serde_json::json!(["set_property", "user-data/torbank/ai", 0]));
                    start_ai_translation(cfg.backend(), ipc.clone(), subs.to_vec(), title.to_string());
                }
                let now_fs = v[0].map(|x| x > 0.5).unwrap_or(false);
                if now_fs != fs {
                    fs = now_fs;
                    emit(Event::Fullscreen(fs));
                }
                if want_pos {
                    if let Some(p) = v[2] {
                        pos = Some(p);
                    }
                    if let Some(d) = v[3] {
                        dur = Some(d);
                    }
                    if let (Some(p), Some(d)) = (pos, dur) {
                        emit(Event::Progress(p, d));
                    }
                }
            }
        }
        tick = tick.wrapping_add(1);
        std::thread::sleep(Duration::from_millis(250));
    }
    if fs {
        emit(Event::Fullscreen(false));
    }
    Ok(Outcome {
        url: url.to_string(),
        player: Some(run.player),
        note,
        position: pos,
        duration: dur,
        filename,
    })
}

/// Kütüphaneden doğrudan bir dosyayı oynat.
/// "Türkçe (AI)": indirilen İngilizce altyazıyı sunucuda çevirip oynatıcıya ekler.
fn start_ai_translation(backend: String, ipc: String, subs: Vec<std::path::PathBuf>, title: String) {
    std::thread::spawn(move || {
        let state = |s: &str| {
            crate::player::command(&ipc, serde_json::json!(["set_property", "user-data/torbank/ai_state", s]));
        };
        let src = subs.iter().find(|p| {
            let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            n.contains(".eng.") || n.contains(".en.")
        });
        let Some(src) = src else {
            state("error:İngilizce altyazı yok");
            return;
        };
        let Ok(text) = std::fs::read_to_string(src) else {
            state("error:dosya okunamadı");
            return;
        };
        match crate::subs::translate_srt(&backend, &text, &title) {
            Ok(tr) => {
                let out = src.with_extension("tr-ai.srt");
                if std::fs::write(&out, tr.as_bytes()).is_err() {
                    state("error:kaydedilemedi");
                    return;
                }
                let path = out.display().to_string();
                crate::player::command(&ipc, serde_json::json!(["sub-add", path, "select", "Türkçe (AI)", "tr"]));
                state("");
            }
            Err(e) => {
                let short: String = e.chars().take(40).collect();
                state(&format!("error:{short}"));
            }
        }
    });
}

pub fn play_file(
    tb: &TorBox,
    cfg: &Config,
    torrent_id: i64,
    file: &TbFile,
    opts: PlayOptions,
    cancel: Arc<AtomicBool>,
    emit: impl Fn(Event),
) -> Result<Outcome, String> {
    emit(Event::Status("Akış linki alınıyor…".into()));
    let url = tb.stream_link(torrent_id, file.id)?;
    let name = base_name(file);
    run_player(cfg, &url, &name, &[], opts, cancel, &emit, String::new(), Some(name.clone()), vec![])
}

/// İndirme için: kaynağı TorBox'a ekler, hazır olmasını bekler ve dosyanın
/// doğrudan linkini döndürür (link, dosya adı, boyut).
pub fn resolve_link(
    tb: &TorBox,
    target: &Target,
    source: &Source,
    cancel: &AtomicBool,
    status: impl Fn(String),
) -> Result<(String, String, u64), String> {
    status("TorBox'a ekleniyor…".into());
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
        status(format!("TorBox hazırlıyor · %{pct:.0}"));
        if start.elapsed() > Duration::from_secs(60 * 60) {
            return Err("TorBox 1 saatte hazırlayamadı".into());
        }
        std::thread::sleep(Duration::from_secs(3));
    };
    let file = pick_file(&torrent.files, target, source.filename.as_deref()).ok_or("Torrentte video dosyası yok")?;
    let url = tb.stream_link(id, file.id)?;
    Ok((url, base_name(file), file.size))
}

/// İndirilmiş (yerel) bir dosyayı oynat.
pub fn play_local(
    cfg: &Config,
    path: &std::path::Path,
    title: &str,
    subs: &[std::path::PathBuf],
    opts: PlayOptions,
    cancel: Arc<AtomicBool>,
    emit: impl Fn(Event),
) -> Result<Outcome, String> {
    let url = path.to_string_lossy().to_string();
    let name = path.file_name().map(|n| n.to_string_lossy().to_string());
    run_player(cfg, &url, title, subs, opts, cancel, &emit, String::new(), name, vec![])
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
    fn anime_batch_uses_absolute_number() {
        let files = vec![
            f(0, "One Piece/[AT] One Piece - 0007 [1080p].mkv", 500),
            f(1, "One Piece/[AT] One Piece - 0054 [1080p].mkv", 400),
        ];
        // Kitsu 54. bölüm = IMDb S04E07
        let t = Target { season: Some(4), episode: Some(7), kitsu: Some(("12".into(), 54)), ..Default::default() };
        assert_eq!(pick_file(&files, &t, None).unwrap().id, 1);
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

#[cfg(test)]
mod ai_tests {
    /// Elle çalıştırılır: mpv + sahte sunucu (TORBANK_TEST_BACKEND) gerekir.
    #[test]
    #[ignore]
    fn ai_translation_adds_track() {
        let backend = std::env::var("TORBANK_TEST_BACKEND").unwrap();
        let ipc = std::env::var("TORBANK_TEST_IPC").unwrap();
        let sub = std::path::PathBuf::from(std::env::var("TORBANK_TEST_SUB").unwrap());
        super::start_ai_translation(backend, ipc.clone(), vec![sub], "Test".into());
        std::thread::sleep(std::time::Duration::from_secs(3));
        let tracks = crate::player::query(&ipc, &["track-list/count"]).unwrap();
        assert!(tracks[0].unwrap() >= 4.0, "{tracks:?}");
    }
}
