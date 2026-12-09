//! Harici oynatıcı (mpv önerilir; yoksa VLC denenir).

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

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

pub struct PlayRequest<'a> {
    pub url: &'a str,
    pub title: &'a str,
    pub subs: &'a [PathBuf],
    pub langs: &'a [String],
    /// Kaldığı yerden devam (saniye)
    pub start: Option<f64>,
    /// Uygulama penceresinin kimliği: verilirse video uygulamanın içinde oynar
    pub wid: Option<i64>,
}

pub struct Running {
    pub child: Child,
    pub player: String,
    pub ipc: Option<String>,
}

fn ipc_path() -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    if cfg!(windows) {
        format!(r"\\.\pipe\torbank-mpv-{pid}-{n}")
    } else {
        std::env::temp_dir().join(format!("torbank-mpv-{pid}-{n}.sock")).display().to_string()
    }
}

/// Kendi kontrol arayüzümüz (mpv'nin varsayılan OSC'si yerine).
const OSC_LUA: &str = include_str!("../assets/torbank-osc.lua");

fn input_conf() -> Option<PathBuf> {
    let p = std::env::temp_dir().join("torbank-input.conf");
    // ESC / geri / tam ekran torbank-osc.lua içinde ele alınıyor
    let conf = "q quit\nBS quit\n";
    std::fs::write(&p, conf).ok().map(|_| p)
}

fn osc_script() -> Option<PathBuf> {
    let p = std::env::temp_dir().join("torbank-osc.lua");
    std::fs::write(&p, OSC_LUA).ok().map(|_| p)
}

pub fn play(player: &str, req: &PlayRequest) -> Result<Running, String> {
    let player = if player.trim().is_empty() { "mpv" } else { player.trim() };

    let try_mpv = |bin: &str| -> std::io::Result<(Child, String)> {
        let ipc = ipc_path();
        let mut c = Command::new(bin);
        c.arg(req.url)
            .arg(format!("--force-media-title={}", req.title))
            .arg(format!("--slang={}", slang(req.langs)))
            .arg("--sub-auto=fuzzy")
            .arg("--sub-codepage=utf8")
            .arg("--cache=yes")
            .arg("--demuxer-max-bytes=512MiB")
            .arg("--demuxer-readahead-secs=60")
            .arg("--hwdec=auto-safe")
            .arg("--osc=no")
            .arg("--osd-bar=no")
            .arg("--cursor-autohide=1500")
            .arg("--keep-open=no")
            .arg("--force-window=immediate")
            .arg("--osd-duration=2500")
            .arg("--osd-font=Segoe UI")
            .arg("--osd-font-size=30")
            .arg(format!("--input-ipc-server={ipc}"))
            .arg(format!("--log-file={}", std::env::temp_dir().join("torbank-mpv.log").display()));
        if let Some(sc) = osc_script() {
            c.arg(format!("--script={}", sc.display()));
        }
        if let Some(conf) = input_conf() {
            c.arg(format!("--input-conf={}", conf.display()));
        }
        if let Some(w) = req.wid {
            c.arg(format!("--wid={w}"));
        }
        if let Some(st) = req.start.filter(|s| *s > 5.0) {
            c.arg(format!("--start={:.0}", st - 3.0));
        }
        for s in req.subs {
            c.arg(format!("--sub-file={}", s.display()));
        }
        hide_console(&mut c);
        c.stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|ch| (ch, ipc))
    };
    let try_vlc = |bin: &str| -> std::io::Result<(Child, String)> {
        let mut c = Command::new(bin);
        c.arg(req.url).arg(format!("--meta-title={}", req.title));
        if let Some(s) = req.subs.first() {
            c.arg(format!("--sub-file={}", s.display()));
        }
        if let Some(st) = req.start.filter(|s| *s > 5.0) {
            c.arg(format!("--start-time={:.0}", st - 3.0));
        }
        hide_console(&mut c);
        c.stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|ch| (ch, String::new()))
    };
    let launch = |bin: &str| {
        if bin.to_lowercase().contains("vlc") { try_vlc(bin) } else { try_mpv(bin) }
    };

    let mut tried = vec![player.to_string()];
    tried.extend(candidates());
    for bin in tried {
        if let Ok((child, ipc)) = launch(&bin) {
            return Ok(Running {
                child,
                player: bin,
                ipc: (!ipc.is_empty()).then_some(ipc),
            });
        }
    }
    Err("Oynatıcı bulunamadı. mpv kurun (winget install --id shinchiro.mpv -e) ya da Ayarlar'dan oynatıcı yolunu girin.".into())
}

#[cfg(windows)]
fn hide_console(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    c.creation_flags(CREATE_NO_WINDOW);
}
#[cfg(not(windows))]
fn hide_console(_c: &mut Command) {}

/// mpv'ye JSON IPC ile özellik sorar (time-pos, duration...).
pub fn query(ipc: &str, props: &[&str]) -> Option<Vec<Option<f64>>> {
    use std::io::{BufRead, BufReader, Write};
    #[cfg(windows)]
    let stream = std::fs::OpenOptions::new().read(true).write(true).open(ipc).ok()?;
    #[cfg(unix)]
    let stream = {
        let s = std::os::unix::net::UnixStream::connect(ipc).ok()?;
        s.set_read_timeout(Some(std::time::Duration::from_secs(2))).ok()?;
        s
    };
    let mut w = stream.try_clone().ok()?;
    let mut req = String::new();
    for (i, p) in props.iter().enumerate() {
        req.push_str(&format!("{{\"command\":[\"get_property\",\"{p}\"],\"request_id\":{}}}\n", i + 1));
    }
    w.write_all(req.as_bytes()).ok()?;
    w.flush().ok()?;
    let mut out = vec![None; props.len()];
    let mut got = 0;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    for _ in 0..50 {
        line.clear();
        if reader.read_line(&mut line).ok()? == 0 {
            break;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        let Some(id) = v.get("request_id").and_then(|x| x.as_u64()) else { continue };
        if id >= 1 && (id as usize) <= props.len() {
            out[id as usize - 1] = v.get("data").and_then(|d| d.as_f64());
            got += 1;
            if got == props.len() {
                break;
            }
        }
    }
    Some(out)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// mpv kurulu ve ekran varken: TORBANK_TEST_VIDEO=/yol cargo test -- --ignored
    #[test]
    #[ignore]
    fn mpv_ipc_reports_position() {
        let video = std::env::var("TORBANK_TEST_VIDEO").expect("TORBANK_TEST_VIDEO");
        let wid = std::env::var("TORBANK_TEST_WID").ok().and_then(|w| w.parse().ok());
        let req = PlayRequest { url: &video, title: "test", subs: &[], langs: &["tur".into()], start: Some(8.0), wid };
        let mut run = play("mpv", &req).expect("mpv");
        std::thread::sleep(std::time::Duration::from_secs(4));
        let v = query(run.ipc.as_deref().unwrap(), &["time-pos", "duration"]).expect("ipc");
        let _ = run.child.kill();
        let (pos, dur) = (v[0].unwrap(), v[1].unwrap());
        assert!(pos >= 5.0 && dur > 19.0, "pos={pos} dur={dur}");
    }
}

/// Gömülü mpv'ye fare/klavye iletmek için kalıcı IPC bağlantısı.
/// Windows'ta --wid ile gömülen mpv girdiyi kendisi almaz; uygulama iletir.
pub struct Remote {
    tx: std::sync::mpsc::Sender<String>,
}

impl Remote {
    pub fn connect(ipc: String) -> Remote {
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            let mut stream = None;
            for _ in 0..40 {
                #[cfg(windows)]
                let s = std::fs::OpenOptions::new().read(true).write(true).open(&ipc).ok();
                #[cfg(unix)]
                let s = std::os::unix::net::UnixStream::connect(&ipc).ok();
                if s.is_some() {
                    stream = s;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            let Some(mut w) = stream else { return };
            // mpv'nin cevaplarını boşalt (yoksa boru dolabilir)
            if let Ok(mut r) = w.try_clone() {
                std::thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    while let Ok(n) = r.read(&mut buf) {
                        if n == 0 {
                            break;
                        }
                    }
                });
            }
            while let Ok(line) = rx.recv() {
                if w.write_all(line.as_bytes()).is_err() {
                    break;
                }
                let _ = w.flush();
            }
        });
        Remote { tx }
    }

    fn send(&self, cmd: serde_json::Value) {
        let mut s = serde_json::json!({ "command": cmd }).to_string();
        s.push('\n');
        let _ = self.tx.send(s);
    }

    pub fn mouse(&self, x: i32, y: i32) {
        self.send(serde_json::json!(["mouse", x, y]));
    }
    pub fn key_down(&self, key: &str) {
        self.send(serde_json::json!(["keydown", key]));
    }
    pub fn key_up(&self, key: &str) {
        self.send(serde_json::json!(["keyup", key]));
    }
    pub fn key_press(&self, key: &str) {
        self.send(serde_json::json!(["keypress", key]));
    }
}
