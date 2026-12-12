//! Ek altyazı kaynakları (yalnız sunucu çekirdeğinde; anahtarlar /etc/naphian.env):
//!
//! - SubDL (SUBDL_API_KEY): çok sayıda Türkçe altyazı; dosyalar zip içinde gelir.
//! - OpenSubtitles.com (OPENSUBTITLES_API_KEY, isteğe bağlı OPENSUBTITLES_USERNAME
//!   ve OPENSUBTITLES_PASSWORD): videonun dosya özetiyle (moviehash) eşleşen, yani
//!   tam oturan altyazıyı bulabilir. Günlük indirme sınırı düşük olduğu için
//!   indirilen her dosya diskte saklanır, aynı dosya bir daha indirilmez.

use crate::catalog::Target;
use crate::http::CLIENT;
use crate::subs::{Sub, VideoHint};
use once_cell::sync::Lazy;
use serde_json::{json, Value};
use std::io::Read;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const OSC: &str = "https://api.opensubtitles.com/api/v1";
const UA: &str = concat!("WatchNaphian v", env!("CARGO_PKG_VERSION"));

fn anahtar(ad: &str) -> Option<String> {
    std::env::var(ad).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}

/// Dil: bizdeki üç harfli kod ↔ kaynakların iki harfli kodu.
const DILLER: &[(&str, &str)] = &[
    ("tur", "tr"), ("eng", "en"), ("ger", "de"), ("deu", "de"), ("fre", "fr"), ("fra", "fr"), ("spa", "es"),
    ("ita", "it"), ("rus", "ru"), ("ara", "ar"), ("por", "pt"), ("pob", "pb"), ("dut", "nl"), ("nld", "nl"),
    ("jpn", "ja"), ("kor", "ko"), ("chi", "zh"), ("zho", "zh"), ("pol", "pl"), ("gre", "el"), ("ell", "el"),
    ("per", "fa"), ("fas", "fa"), ("aze", "az"),
];

fn iki(l: &str) -> Option<&'static str> {
    DILLER.iter().find(|(u, _)| *u == l).map(|(_, i)| *i)
}
fn uc(l: &str) -> String {
    let l = l.to_lowercase();
    DILLER.iter().find(|(_, i)| *i == l).map(|(u, _)| u.to_string()).unwrap_or(l)
}

/// Diskteki önbellek klasörü (systemd StateDirectory).
fn onbellek() -> Option<std::path::PathBuf> {
    let d = std::path::PathBuf::from(std::env::var("CEKIRDEK_ONBELLEK").unwrap_or_else(|_| "/var/lib/naphian-cekirdek".into()));
    std::fs::create_dir_all(d.join("altyazi")).ok()?;
    Some(d.join("altyazi"))
}

// ------------------------------------------------------------------ SubDL

pub fn subdl(target: &Target, langs: &[String]) -> Vec<Sub> {
    let (Some(key), Some(imdb)) = (anahtar("SUBDL_API_KEY"), target.imdb.as_deref()) else { return vec![] };
    let diller: Vec<String> = langs.iter().filter_map(|l| iki(l)).map(|l| l.to_uppercase()).collect();
    if diller.is_empty() {
        return vec![];
    }
    let mut q = vec![
        ("api_key", key),
        ("imdb_id", imdb.to_string()),
        ("languages", diller.join(",")),
        ("subs_per_page", "30".into()),
    ];
    match (target.season, target.episode) {
        (Some(s), Some(e)) => {
            q.push(("type", "tv".into()));
            q.push(("season_number", s.to_string()));
            q.push(("episode_number", e.to_string()));
        }
        _ => q.push(("type", "movie".into())),
    }
    let Ok(resp) = CLIENT.get("https://api.subdl.com/api/v1/subtitles").query(&q).timeout(Duration::from_secs(15)).send() else {
        return vec![];
    };
    let Ok(v) = resp.json::<Value>() else { return vec![] };
    v.get("subtitles")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let url = s.get("url")?.as_str()?;
            let dil = s.get("language").and_then(Value::as_str).unwrap_or("");
            let yayin = s.get("release_name").and_then(Value::as_str).unwrap_or("").to_string();
            Some(Sub {
                lang: uc(dil),
                url: format!("subdl:https://dl.subdl.com{url}"),
                group: crate::altyazi_esle::grup(&yayin).unwrap_or_default(),
                format: String::new(),
                release: yayin,
                fps: 0.0,
                hash: false,
            })
        })
        .collect()
}

/// Dosya adındaki (sezon, bölüm): "S01E02", "1x02"; sezonsuz "E02", "Ep 2", "2. Bölüm".
fn addaki_bolum(ad: &str) -> Option<(Option<u32>, u32)> {
    static TAM: Lazy<regex::Regex> = Lazy::new(|| {
        regex::Regex::new(r"(?i)(?:^|[^a-z0-9])(?:s(\d{1,2})[ ._-]*e(\d{1,3})|(\d{1,2})x(\d{2,3}))(?:[^0-9]|$)").unwrap()
    });
    static TEK: Lazy<regex::Regex> = Lazy::new(|| {
        regex::Regex::new(r"(?i)(?:(?:^|[^a-z0-9])(?:e|ep|episode|bolum|bölüm)[ ._-]*(\d{1,3})(?:[^0-9]|$)|(?:^|[^0-9])(\d{1,3})[ ._-]*(?:bolum|bölüm))").unwrap()
    });
    let sayi = |m: Option<regex::Match>| m.and_then(|m| m.as_str().parse().ok());
    if let Some(c) = TAM.captures(ad) {
        return Some((sayi(c.get(1).or(c.get(3))), sayi(c.get(2).or(c.get(4)))?));
    }
    let c = TEK.captures(ad)?;
    Some((None, sayi(c.get(1).or(c.get(2)))?))
}

/// Zip içinden doğru .srt'yi çıkarır. Dizide bölümü tutan dosya; hiçbiri tutmuyorsa
/// yalnız tek ve bölümü yazmayan dosya kabul edilir (yanlış bölüm vermektense hiç verme).
/// Filmde en büyüğü.
fn zipten_srt(veri: &[u8], target: &Target) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(veri)).ok()?;
    let mut dosyalar = vec![]; // (sıra, boyut, addaki bölüm)
    for i in 0..z.len() {
        let Ok(f) = z.by_index(i) else { continue };
        if !f.name().to_lowercase().ends_with(".srt") || f.size() > 5_000_000 {
            continue;
        }
        let ad = f.name().rsplit(['/', '\\']).next().unwrap_or("").to_string();
        dosyalar.push((i, f.size(), addaki_bolum(&ad)));
    }
    if let (Some(s), Some(e)) = (target.season, target.episode) {
        let tek = dosyalar.len() == 1;
        dosyalar.retain(|(_, _, b)| match b {
            Some((sezon, bolum)) => *bolum == e && sezon.is_none_or(|x| x == s),
            None => tek,
        });
    }
    let sira = dosyalar.iter().max_by_key(|d| d.1)?.0;
    let mut out = Vec::new();
    z.by_index(sira).ok()?.read_to_end(&mut out).ok()?;
    Some(out)
}

// ------------------------------------------------------- OpenSubtitles.com

/// Oturum jetonu (24 saat geçerli; yoksa yalnız anahtarla, daha düşük sınırla).
static OSC_JETON: Lazy<Mutex<Option<(Instant, String, String)>>> = Lazy::new(|| Mutex::new(None));

fn osc_jeton(key: &str) -> Option<(String, String)> {
    let (u, p) = (anahtar("OPENSUBTITLES_USERNAME")?, anahtar("OPENSUBTITLES_PASSWORD")?);
    let mut g = OSC_JETON.lock().ok()?;
    if let Some((t, j, b)) = g.as_ref() {
        if t.elapsed() < Duration::from_secs(20 * 3600) {
            return Some((j.clone(), b.clone()));
        }
    }
    let v: Value = CLIENT
        .post(format!("{OSC}/login"))
        .header("Api-Key", key)
        .header("User-Agent", UA)
        .timeout(Duration::from_secs(15))
        .json(&json!({ "username": u, "password": p }))
        .send()
        .ok()?
        .json()
        .ok()?;
    let j = v.get("token")?.as_str()?.to_string();
    let b = v.get("base_url").and_then(Value::as_str).map(|b| format!("https://{b}/api/v1")).unwrap_or_else(|| OSC.into());
    *g = Some((Instant::now(), j.clone(), b.clone()));
    Some((j, b))
}

pub fn opensubtitles(target: &Target, hint: &VideoHint, langs: &[String]) -> Vec<Sub> {
    let (Some(key), Some(imdb)) = (anahtar("OPENSUBTITLES_API_KEY"), target.imdb.as_deref()) else { return vec![] };
    let mut diller: Vec<&str> = langs.iter().filter_map(|l| iki(l)).collect();
    diller.sort();
    diller.dedup();
    if diller.is_empty() {
        return vec![];
    }
    let no = imdb.trim_start_matches("tt").trim_start_matches('0').to_string();
    // API parametreleri alfabetik sırada ve küçük harfle ister (yoksa yönlendirir)
    let mut q: Vec<(&str, String)> = vec![("languages", diller.join(","))];
    if let Some(h) = &hint.hash {
        q.push(("moviehash", h.to_lowercase()));
    }
    match (target.season, target.episode) {
        (Some(s), Some(e)) => {
            q.push(("episode_number", e.to_string()));
            q.push(("parent_imdb_id", no));
            q.push(("season_number", s.to_string()));
        }
        _ => q.push(("imdb_id", no)),
    }
    q.sort_by(|a, b| a.0.cmp(b.0));
    let Ok(resp) = CLIENT
        .get(format!("{OSC}/subtitles"))
        .query(&q)
        .header("Api-Key", &key)
        .header("User-Agent", UA)
        .timeout(Duration::from_secs(15))
        .send()
    else {
        return vec![];
    };
    let Ok(v) = resp.json::<Value>() else { return vec![] };
    v.get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let a = d.get("attributes")?;
            // makine çevirisi altyazılar zayıf; Türkçe (AI) zaten var
            if a.get("machine_translated").and_then(Value::as_bool) == Some(true)
                || a.get("ai_translated").and_then(Value::as_bool) == Some(true)
            {
                return None;
            }
            let dosya = a.get("files")?.as_array()?.first()?;
            let id = dosya.get("file_id")?.as_i64()?;
            let yayin = a.get("release").and_then(Value::as_str).unwrap_or("").to_string();
            Some(Sub {
                lang: uc(a.get("language").and_then(Value::as_str).unwrap_or("")),
                url: format!("osc:{id}"),
                group: crate::altyazi_esle::grup(&yayin).unwrap_or_default(),
                format: String::new(),
                release: yayin,
                fps: a.get("fps").and_then(Value::as_f64).unwrap_or(0.0),
                hash: a.get("moviehash_match").and_then(Value::as_bool) == Some(true),
            })
        })
        .collect()
}

fn osc_indir(id: i64) -> Option<Vec<u8>> {
    let yol = onbellek().map(|d| d.join(format!("osc-{id}.srt")));
    if let Some(b) = yol.as_ref().and_then(|p| std::fs::read(p).ok()) {
        return Some(b);
    }
    let key = anahtar("OPENSUBTITLES_API_KEY")?;
    // API saniyede bir indirme isteği kabul ediyor: istekleri sıraya koy
    static SIRA: Lazy<Mutex<Option<Instant>>> = Lazy::new(|| Mutex::new(None));
    let mut son = SIRA.lock().ok()?;
    if let Some(t) = *son {
        let bekle = Duration::from_millis(1100).saturating_sub(t.elapsed());
        std::thread::sleep(bekle);
    }
    *son = Some(Instant::now());
    let (jeton, taban) = osc_jeton(&key).map(|(j, b)| (Some(j), b)).unwrap_or((None, OSC.into()));
    let mut req = CLIENT
        .post(format!("{taban}/download"))
        .header("Api-Key", &key)
        .header("User-Agent", UA)
        .timeout(Duration::from_secs(20))
        .json(&json!({ "file_id": id }));
    if let Some(j) = jeton {
        req = req.bearer_auth(j);
    }
    let v: Value = req.send().ok()?.json().ok()?;
    let Some(link) = v.get("link").and_then(Value::as_str) else {
        eprintln!("OpenSubtitles indirme: {}", v.get("message").and_then(Value::as_str).unwrap_or("bağlantı yok"));
        return None;
    };
    let b = CLIENT.get(link).timeout(Duration::from_secs(20)).send().ok()?.bytes().ok()?.to_vec();
    if let (Some(p), false) = (yol, b.is_empty()) {
        let _ = std::fs::write(p, &b);
    }
    Some(b)
}

/// Kaynağa göre altyazı dosyasının ham baytları. `None`: bu modülün adresi değil.
pub fn indir(url: &str, target: &Target) -> Option<Option<Vec<u8>>> {
    if let Some(id) = url.strip_prefix("osc:") {
        return Some(id.parse().ok().and_then(osc_indir));
    }
    if let Some(u) = url.strip_prefix("subdl:") {
        let yol = onbellek().map(|d| {
            let ad: String = u.rsplit('/').next().unwrap_or("x").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
            let ek = target.episode.map(|e| format!("-b{}e{e}", target.season.unwrap_or(0))).unwrap_or_default();
            d.join(format!("subdl-{ad}{ek}.srt"))
        });
        if let Some(b) = yol.as_ref().and_then(|p| std::fs::read(p).ok()) {
            return Some(Some(b));
        }
        let zip = CLIENT.get(u).timeout(Duration::from_secs(20)).send().ok().and_then(|r| r.bytes().ok());
        let srt = zip.and_then(|z| zipten_srt(&z, target));
        if let (Some(p), Some(b)) = (yol, srt.as_ref()) {
            let _ = std::fs::write(p, b);
        }
        return Some(srt);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn dil_kodlari() {
        assert_eq!(iki("tur"), Some("tr"));
        assert_eq!(uc("TR"), "tur");
        assert_eq!(uc("en"), "eng");
    }

    #[test]
    fn addan_bolum_okur() {
        assert_eq!(addaki_bolum("Dizi.S01E02.1080p.srt"), Some((Some(1), 2)));
        assert_eq!(addaki_bolum("Dizi 11x02.srt"), Some((Some(11), 2)));
        assert_eq!(addaki_bolum("Dizi - Ep 5.srt"), Some((None, 5)));
        assert_eq!(addaki_bolum("Dizi 7. Bölüm.srt"), Some((None, 7)));
        assert_eq!(addaki_bolum("Dizi.1920x1080.x264.srt"), None);
    }

    #[test]
    fn zipten_bolumu_secer() {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("Dizi.S01E01.srt", o).unwrap();
            z.write_all(b"1\n00:00:01,000 --> 00:00:02,000\nbir bir bir bir\n").unwrap();
            z.start_file("Dizi.S01E02.srt", o).unwrap();
            z.write_all(b"1\n00:00:01,000 --> 00:00:02,000\niki\n").unwrap();
            z.finish().unwrap();
        }
        let t = Target { title: "Dizi".into(), imdb: None, season: Some(1), episode: Some(2), kitsu: None, turkish: false, ses_dili: None };
        assert!(String::from_utf8(zipten_srt(buf.get_ref(), &t).unwrap()).unwrap().contains("iki"));
        // istenen bölüm zip'te yoksa başka bölüm verilmez
        assert!(zipten_srt(buf.get_ref(), &Target { episode: Some(3), ..t.clone() }).is_none());
        let film = Target { season: None, episode: None, ..t };
        assert!(String::from_utf8(zipten_srt(buf.get_ref(), &film).unwrap()).unwrap().contains("bir bir"));
    }
}
