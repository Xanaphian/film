//! Harici oynatıcı (mpv önerilir; yoksa VLC denenir).

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// ISO 639-2 → mpv'nin de anladığı kısa kodlarla birlikte dil listesi.
fn slang(langs: &[String]) -> String {
    let mut v = Vec::new();
    for l in langs {
        let l = l.to_lowercase();
        let short = match l.as_str() {
            "tur" => "tr",
            "eng" => "en",
            "ger" | "deu" => "de",
            "fre" | "fra" => "fr",
            "spa" => "es",
            "ita" => "it",
            "jpn" => "ja",
            "rus" => "ru",
            "ara" => "ar",
            _ => "",
        };
        if !short.is_empty() {
            v.push(short.to_string());
        }
        v.push(l);
    }
    v.join(",")
}

pub fn play(player: &str, url: &str, title: &str, subs: &[PathBuf], langs: &[String]) -> Result<String, String> {
    let player = if player.trim().is_empty() { "mpv" } else { player.trim() };
    let is_vlc = player.to_lowercase().contains("vlc");

    let try_mpv = |bin: &str| {
        let mut c = Command::new(bin);
        c.arg(url)
            .arg(format!("--force-media-title={title}"))
            .arg(format!("--slang={}", slang(langs)))
            .arg("--sub-auto=fuzzy")
            .arg("--cache=yes")
            .arg("--demuxer-max-bytes=512MiB")
            .arg("--demuxer-readahead-secs=60");
        for s in subs {
            c.arg(format!("--sub-file={}", s.display()));
        }
        c.stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    };
    let try_vlc = |bin: &str| {
        let mut c = Command::new(bin);
        c.arg(url).arg(format!("--meta-title={title}"));
        if let Some(s) = subs.first() {
            c.arg(format!("--sub-file={}", s.display()));
        }
        c.stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    };

    let first = if is_vlc { try_vlc(player) } else { try_mpv(player) };
    if first.is_ok() {
        return Ok(player.to_string());
    }
    // Yedekler
    #[allow(unused_mut)]
    let mut candidates: Vec<&str> = vec!["mpv", "vlc"];
    #[cfg(target_os = "windows")]
    candidates.extend([
        r"C:\Program Files\mpv\mpv.exe",
        r"C:\Program Files\VideoLAN\VLC\vlc.exe",
    ]);
    #[cfg(target_os = "macos")]
    candidates.extend([
        "/opt/homebrew/bin/mpv",
        "/usr/local/bin/mpv",
        "/Applications/mpv.app/Contents/MacOS/mpv",
        "/Applications/VLC.app/Contents/MacOS/VLC",
    ]);
    for c in candidates {
        let r = if c.to_lowercase().contains("vlc") { try_vlc(c) } else { try_mpv(c) };
        if r.is_ok() {
            return Ok(c.to_string());
        }
    }
    Err("Oynatıcı bulunamadı. mpv kurun (https://mpv.io) ya da Ayarlar'dan oynatıcı yolunu girin. Link panoya kopyalanabilir.".into())
}
