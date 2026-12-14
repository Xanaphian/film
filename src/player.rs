//! Harici oynatıcı (mpv önerilir; yoksa VLC denenir).

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

/// TMDB'nin iki harfli dil kodu → `--alang` listesi (dosyalarda üç harfli kod da olur).
pub fn ses_dilleri(kod: &str) -> String {
    let uc = match kod {
        "tr" => "tur,tr-TR",
        "en" => "eng,en-US",
        "de" => "ger,deu",
        "fr" => "fre,fra",
        "es" => "spa",
        "it" => "ita",
        "ja" => "jpn",
        "ko" => "kor",
        "ru" => "rus",
        "zh" | "cn" => "zh,chi,zho,yue,cmn",
        "pt" => "por",
        "hi" => "hin",
        "ar" => "ara",
        "fa" => "per,fas",
        "da" => "dan",
        "sv" => "swe",
        "no" => "nor,nob",
        "nl" => "dut,nld",
        "pl" => "pol",
        "uk" => "ukr",
        "th" => "tha",
        "he" => "heb",
        "el" => "gre,ell",
        "fi" => "fin",
        "is" => "ice,isl",
        "hu" => "hun",
        "cs" => "cze,ces",
        "ro" => "rum,ron",
        "bg" => "bul",
        "sr" => "srp",
        "hr" => "hrv",
        "id" => "ind",
        "vi" => "vie",
        "ta" => "tam",
        "te" => "tel",
        "ml" => "mal",
        "bn" => "ben",
        "ur" => "urd",
        "ka" => "geo,kat",
        "et" => "est",
        _ => return kod.to_string(),
    };
    format!("{kod},{uc}")
}

/// Dosyadaki ses izlerinden (dil etiketleri) beklenen dilde olan var mı? Etiketsiz iz
/// ya da tanımadığımız dil varsa bilinemez: `true`.
pub fn ses_var(kod: &str, izler: &[String]) -> bool {
    let k = ses_dilleri(kod);
    if !k.contains(',') {
        return true;
    }
    izler.is_empty()
        || izler.iter().any(|i| {
            let i = i.to_lowercase();
            i.is_empty() || i == "und" || i == "mul" || k.split(',').any(|x| i == x || i.split('-').next() == Some(x))
        })
}

pub struct PlayRequest<'a> {
    pub url: &'a str,
    pub title: &'a str,
    pub subs: &'a [PathBuf],
    /// Kaldığı yerden devam (saniye)
    pub start: Option<f64>,
    /// Uygulama penceresinin kimliği: verilirse video uygulamanın içinde oynar
    pub wid: Option<i64>,
    /// Kullanıcı tercihlerinden ek mpv seçenekleri
    pub extra: Vec<String>,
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

/// Altyazıyı sese göre otomatik eşitleyen betik.
const SYNC_LUA: &str = include_str!("../assets/torbank-sync.lua");

fn sync_script() -> Option<PathBuf> {
    let p = std::env::temp_dir().join("torbank_sync.lua");
    std::fs::write(&p, SYNC_LUA).ok().map(|_| p)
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
        // içindeki oynatıcı herkeste aynı davransın: bilgisayardaki mpv ayarları karışmaz
        if crate::oynatici::bizim(bin) {
            c.arg("--config=no");
        }
        c.arg(req.url)
            .arg(format!("--force-media-title={}", req.title))
            .arg("--slang=tr,tur,tr-TR")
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
        if let Some(sc) = sync_script() {
            c.arg(format!("--script={}", sc.display()));
        }
        if let Some(conf) = input_conf() {
            c.arg(format!("--input-conf={}", conf.display()));
        }
        if let Some(w) = req.wid {
            c.arg(format!("--wid={w}"));
            if cfg!(windows) {
                // Girdi uygulama tarafından iletiliyor (çift tıklamayı önlemek için mpv'ninkini kapat)
                c.arg("--input-cursor=no").arg("--input-vo-keyboard=no");
            }
        }
        if let Some(st) = req.start.filter(|s| *s > 5.0) {
            c.arg(format!("--start={:.0}", st - 3.0));
        }
        for s in req.subs {
            c.arg(format!("--sub-file={}", s.display()));
        }
        c.args(&req.extra);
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

    // Kullanıcı başka oynatıcı yazmadıysa uygulamanın içindeki; o da açılmazsa kurulu olanlar
    let icindeki = crate::oynatici::hazir().map(|p| p.display().to_string());
    let mut tried = vec![];
    if player != "mpv" {
        tried.push(player.to_string());
    }
    tried.extend(icindeki);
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
    Err("Oynatıcı açılamadı. Uygulamayı yeniden başlatmayı deneyin; düzelmezse virüs programı mpv.exe'yi engelliyor olabilir.".into())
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
    let v = query_values(ipc, props)?;
    Some(v.into_iter().map(|x| x.and_then(|d| d.as_f64())).collect())
}

/// mpv'nin IPC borusu. Başka bir bağlantı tam o an açılıyorsa Windows "meşgul" (231)
/// der; komut kaybolmasın diye kısa süre yeniden denenir.
#[cfg(windows)]
fn open_pipe(ipc: &str) -> std::io::Result<std::fs::File> {
    let mut kalan = 20;
    loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(ipc) {
            Err(e) if e.raw_os_error() == Some(231) && kalan > 0 => {
                kalan -= 1;
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            r => return r,
        }
    }
}

/// Özellikleri ham JSON değeri olarak sorar (track-list gibi).
pub fn query_values(ipc: &str, props: &[&str]) -> Option<Vec<Option<serde_json::Value>>> {
    use std::io::{BufRead, BufReader, Write};
    #[cfg(windows)]
    let stream = open_pipe(ipc).ok()?;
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
            out[id as usize - 1] = v.get("data").cloned();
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
    // Mac: uygulama paketinin içindeki mpv (Watch Naphian.app/Contents/Resources/mpv.app)
    #[cfg(target_os = "macos")]
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        let p = dir.join("../Resources/mpv.app/Contents/MacOS/mpv");
        if p.is_file() {
            v.insert(0, p.display().to_string());
        }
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
        let req = PlayRequest { url: &video, title: "test", subs: &[], start: Some(8.0), wid, extra: vec![] };
        let mut run = play("mpv", &req).expect("mpv");
        println!("oynatıcı: {}", run.player);
        #[cfg(oynatici_icinde)]
        assert!(crate::oynatici::bizim(&run.player));
        std::thread::sleep(std::time::Duration::from_secs(4));
        let v = query(run.ipc.as_deref().unwrap(), &["time-pos", "duration"]).expect("ipc");
        let _ = run.child.kill();
        let (pos, dur) = (v[0].unwrap(), v[1].unwrap());
        assert!(pos >= 5.0 && dur > 19.0, "pos={pos} dur={dur}");
    }
}

/// Gömülü mpv'ye fare/klavye iletmek için kalıcı IPC bağlantısı.
/// Windows'ta --wid ile gömülen mpv'de girdiyi güvenilir şekilde biz veriyoruz:
/// imleç ve tuşlar doğrudan Windows'tan okunup IPC ile iletilir.
pub struct Remote {
    tx: std::sync::mpsc::Sender<String>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Remote {
    pub fn connect(ipc: String, wid: Option<i64>) -> Remote {
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        std::thread::spawn(move || {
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
            let Some(w) = stream else { return };
            pump(w, rx);
        });
        #[cfg(windows)]
        if let Some(h) = wid {
            let (tx2, stop2) = (tx.clone(), stop.clone());
            std::thread::spawn(move || win_input::poll(h as isize, tx2, stop2));
        }
        #[cfg(not(windows))]
        let _ = wid;
        Remote { tx, stop }
    }

    fn send(&self, cmd: serde_json::Value) {
        let _ = self.tx.send(cmd_line(cmd));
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

/// Komutları yazar, mpv'nin cevaplarını boşaltır.
///
/// Windows'ta adlandırılmış boru eşzamanlı (overlapped olmayan) açıldığından
/// aynı tutamaçta bekleyen bir okuma, yazmaları da kilitler. Bu yüzden ayrı bir
/// okuma iş parçacığı yerine tek iş parçacığında, yalnızca veri varken okuruz.
#[cfg(windows)]
fn pump(mut w: std::fs::File, rx: std::sync::mpsc::Receiver<String>) {
    use std::io::{Read, Write};
    use std::os::windows::io::AsRawHandle;
    use std::sync::mpsc::RecvTimeoutError;
    let drain = |f: &mut std::fs::File| -> bool {
        let mut buf = [0u8; 8192];
        loop {
            let mut avail: u32 = 0;
            let ok = unsafe {
                windows_sys::Win32::System::Pipes::PeekNamedPipe(
                    f.as_raw_handle() as _,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut avail,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return false;
            }
            if avail == 0 {
                return true;
            }
            let n = (avail as usize).min(buf.len());
            if f.read(&mut buf[..n]).map(|r| r == 0).unwrap_or(true) {
                return false;
            }
        }
    };
    // Olay bildirimlerini kapat: borudan yalnızca cevaplar gelsin
    let _ = w.write_all(cmd_line(serde_json::json!(["disable_event", "all"])).as_bytes());
    loop {
        match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(mut line) => {
                // Biriken komutları tek seferde yaz (fare hareketleri)
                while let Ok(more) = rx.try_recv() {
                    line.push_str(&more);
                }
                if w.write_all(line.as_bytes()).is_err() {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if !drain(&mut w) {
            return;
        }
    }
}

#[cfg(unix)]
fn pump(mut w: std::os::unix::net::UnixStream, rx: std::sync::mpsc::Receiver<String>) {
    use std::io::{Read, Write};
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
}

fn cmd_line(cmd: serde_json::Value) -> String {
    let mut s = serde_json::json!({ "command": cmd }).to_string();
    s.push('\n');
    s
}

#[cfg(windows)]
mod win_input {
    use super::cmd_line;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Sender;
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GetClientRect, GetCursorPos, GetForegroundWindow, GA_ROOT};

    const KEYS: &[(u16, &str, bool)] = &[
        (VK_SPACE, "SPACE", false),
        (VK_ESCAPE, "ESC", false),
        (VK_LEFT, "LEFT", true),
        (VK_RIGHT, "RIGHT", true),
        (VK_UP, "UP", true),
        (VK_DOWN, "DOWN", true),
        (b'F' as u16, "f", false),
        (b'M' as u16, "m", false),
        (b'Q' as u16, "q", false),
        (VK_BACK, "BS", false),
    ];

    fn down(vk: u16) -> bool {
        unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
    }

    pub fn poll(hwnd: isize, tx: Sender<String>, stop: Arc<AtomicBool>) {
        let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
        let mut last_pos = (i32::MIN, i32::MIN);
        let mut lbtn = false;
        let mut sent_down = false;
        let mut keys: Vec<(bool, Instant)> = vec![(false, Instant::now()); KEYS.len()];
        let send = |v: serde_json::Value| tx.send(cmd_line(v)).is_ok();
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(15));
            let fg = unsafe {
                let f = GetForegroundWindow();
                f == hwnd || (!f.is_null() && GetAncestor(f, GA_ROOT) == GetAncestor(hwnd, GA_ROOT))
            };
            let mut pt = POINT { x: 0, y: 0 };
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            let inside = unsafe {
                GetCursorPos(&mut pt) != 0
                    && ScreenToClient(hwnd, &mut pt) != 0
                    && GetClientRect(hwnd, &mut rc) != 0
            } && pt.x >= 0
                && pt.y >= 0
                && pt.x < rc.right
                && pt.y < rc.bottom;

            if fg && inside && (pt.x, pt.y) != last_pos {
                last_pos = (pt.x, pt.y);
                if !send(serde_json::json!(["mouse", pt.x, pt.y])) {
                    return;
                }
            } else if !(fg && inside) && last_pos != (i32::MIN, i32::MIN) {
                // imleç oynatıcıdan çıktı (görev çubuğu, başka pencere): arayüz son
                // konumu "hâlâ kontrollerin üstünde" sanıp açık kalmasın
                last_pos = (i32::MIN, i32::MIN);
                send(serde_json::json!(["script-message", "tb-mouse-leave"]));
            }
            let now_l = down(VK_LBUTTON);
            if now_l != lbtn {
                lbtn = now_l;
                if now_l && fg && inside {
                    send(serde_json::json!(["keydown", "MBTN_LEFT"]));
                    sent_down = true;
                } else if !now_l && sent_down {
                    send(serde_json::json!(["keyup", "MBTN_LEFT"]));
                    sent_down = false;
                }
            }
            for (i, (vk, name, repeat)) in KEYS.iter().enumerate() {
                let d = fg && down(*vk);
                let (was, since) = keys[i];
                if d && !was {
                    keys[i] = (true, Instant::now());
                    send(serde_json::json!(["keypress", name]));
                } else if d && *repeat && since.elapsed() > Duration::from_millis(450) {
                    keys[i] = (true, Instant::now() - Duration::from_millis(330));
                    send(serde_json::json!(["keypress", name]));
                } else if !d && was {
                    keys[i] = (false, Instant::now());
                }
            }
        }
    }
}

/// mpv'ye tek seferlik IPC komutu gönderir.
pub fn command(ipc: &str, cmd: serde_json::Value) -> bool {
    use std::io::Write;
    #[cfg(windows)]
    let stream = open_pipe(ipc);
    #[cfg(unix)]
    let stream = std::os::unix::net::UnixStream::connect(ipc);
    let Ok(mut s) = stream else { return false };
    s.write_all(cmd_line(cmd).as_bytes()).is_ok() && s.flush().is_ok()
}

/// Dosyası değişen harici altyazıyı yeniler. mpv'nin `sub-reload`'u yenilediği altyazıyı hep
/// açıyor: altyazı kapalıyken (dublaj) açılmasın, başka altyazı açıkken yerine geçmesin diye
/// seçili olmayan iz çıkarılıp açılmadan yeniden eklenir.
pub fn altyazi_yenile(ipc: &str, id: i64) {
    use serde_json::{json, Value};
    let izler = query_values(ipc, &["track-list"]).and_then(|mut v| v.remove(0)).unwrap_or_default();
    let Some(t) = izler.as_array().into_iter().flatten().find(|t| t["type"] == "sub" && t["id"] == id) else { return };
    if t["selected"] == true {
        command(ipc, json!(["sub-reload", id]));
    } else if let Some(dosya) = t["external-filename"].as_str() {
        let yazi = |k: &str| t.get(k).and_then(Value::as_str).unwrap_or("");
        command(ipc, json!(["sub-remove", id]));
        command(ipc, json!(["sub-add", dosya, "auto", yazi("title"), yazi("lang")]));
    }
}

#[cfg(test)]
mod ses_testleri {
    #[test]
    fn beklenen_ses_var_mi() {
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(super::ses_var("de", &v(&["rus", "ger"])));
        assert!(super::ses_var("de", &v(&["de-DE"])));
        assert!(!super::ses_var("de", &v(&["rus", "eng"])));
        assert!(super::ses_var("de", &v(&["rus", ""]))); // etiketsiz iz: bilinemez
        assert!(super::ses_var("de", &[]));
        assert!(super::ses_var("xq", &v(&["rus"]))); // tanınmayan dil
    }
}
