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
    // Yedekler: PATH'te olmasa da bilinen kurulum yerlerini tara
    let candidates = candidates();
    for c in &candidates {
        let r = if c.to_lowercase().contains("vlc") { try_vlc(c) } else { try_mpv(c) };
        if r.is_ok() {
            return Ok(c.to_string());
        }
    }
    Err("Oynatıcı bulunamadı. mpv kurun (https://mpv.io) ya da Ayarlar'dan oynatıcı yolunu girin. Link panoya kopyalanabilir.".into())
}

/// mpv/VLC için olası konumlar (önce mpv).
fn candidates() -> Vec<String> {
    let mut v: Vec<String> = vec!["mpv".into()];
    // torbank'ın yanına konmuş taşınabilir mpv
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        for n in ["mpv.exe", "mpv/mpv.exe", "mpv"] {
            let p = dir.join(n);
            if p.is_file() {
                v.push(p.display().to_string());
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        let env = |k: &str| std::env::var(k).unwrap_or_default();
        let local = env("LOCALAPPDATA");
        let home = env("USERPROFILE");
        let mut fixed = vec![
            format!(r"{local}\Microsoft\WinGet\Links\mpv.exe"),
            format!(r"{home}\scoop\apps\mpv\current\mpv.exe"),
            format!(r"{home}\scoop\shims\mpv.exe"),
            format!(r"{}\chocolatey\bin\mpv.exe", env("ProgramData")),
            r"C:\Program Files\mpv\mpv.exe".to_string(),
            r"C:\Program Files\MPV Player\mpv.exe".to_string(),
            format!(r"{local}\Programs\mpv\mpv.exe"),
        ];
        // winget paketleri: %LOCALAPPDATA%\Microsoft\WinGet\Packages\*mpv*\**\mpv.exe
        let pkgs = std::path::Path::new(&local).join(r"Microsoft\WinGet\Packages");
        if let Ok(rd) = std::fs::read_dir(&pkgs) {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().to_lowercase().contains("mpv") {
                    if let Some(p) = find_file(&e.path(), "mpv.exe", 3) {
                        fixed.push(p.display().to_string());
                    }
                }
            }
        }
        fixed.push(r"C:\Program Files\VideoLAN\VLC\vlc.exe".into());
        fixed.push(r"C:\Program Files (x86)\VideoLAN\VLC\vlc.exe".into());
        v.extend(fixed.into_iter().filter(|p| std::path::Path::new(p).is_file()));
    }
    #[cfg(target_os = "macos")]
    v.extend(
        [
            "/opt/homebrew/bin/mpv",
            "/usr/local/bin/mpv",
            "/Applications/mpv.app/Contents/MacOS/mpv",
            "/Applications/VLC.app/Contents/MacOS/VLC",
        ]
        .map(String::from),
    );
    v.push("vlc".into());
    v
}

#[allow(dead_code)]
fn find_file(dir: &std::path::Path, name: &str, depth: u32) -> Option<std::path::PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut subdirs = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if p.is_file() && e.file_name().to_string_lossy().eq_ignore_ascii_case(name) {
            return Some(p);
        }
        if p.is_dir() {
            subdirs.push(p);
        }
    }
    if depth == 0 {
        return None;
    }
    subdirs.into_iter().find_map(|d| find_file(&d, name, depth - 1))
}
