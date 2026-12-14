//! Altyazılar: OpenSubtitles (Stremio v3 eklentisi, anahtarsız); sunucu
//! çekirdeğinde ayrıca SubDL ve OpenSubtitles.com (altyazi_kaynak.rs).
//! Ayrıca mpv, videonun içindeki gömülü altyazıları da otomatik gösterir.

use crate::catalog::Target;
use crate::http::{get_json, Result, CLIENT};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;

fn opensubs_base() -> String {
    std::env::var("TORBANK_OPENSUBS").unwrap_or_else(|_| "https://opensubtitles-v3.strem.io".to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sub {
    pub lang: String,
    pub url: String,
    /// Altyazının hazırlandığı kopya (OpenSubtitles yayın adı), grup, kaynak, fps
    #[serde(default)]
    pub release: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub fps: f64,
    /// Videonun dosya özetiyle (moviehash) eşleşti mi
    #[serde(default)]
    pub hash: bool,
}

impl Sub {
    /// Bu videoyla aynı kopyadan olma ihtimali (altyazi_esle::uyum)
    pub fn uyum(&self, hint: &VideoHint) -> i32 {
        crate::altyazi_esle::uyum(self.hash, &self.release, &self.group, &self.format, hint.filename.as_deref())
    }
}

/// Videoya özgü ipuçları: OpenSubtitles bunlarla aynı sürüme (aynı kesime,
/// aynı kare hızına) ait altyazıları öne alır; kaymayı büyük ölçüde önler.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VideoHint {
    pub hash: Option<String>,
    pub size: Option<u64>,
    pub filename: Option<String>,
}

/// OpenSubtitles "moviehash": boyut + ilk ve son 64 KB'ın 64 bitlik toplamı.
/// Akış linkinden iki küçük Range isteğiyle hesaplanır.
pub fn moviehash(url: &str) -> Option<(String, u64)> {
    const CHUNK: u64 = 65536;
    let get = |range: String| -> Option<(Vec<u8>, Option<u64>)> {
        let resp = CLIENT.get(url).header("Range", range).send().ok()?;
        if resp.status().as_u16() != 206 {
            return None;
        }
        let total = resp
            .headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit('/').next())
            .and_then(|v| v.parse::<u64>().ok());
        Some((resp.bytes().ok()?.to_vec(), total))
    };
    let (head, total) = get(format!("bytes=0-{}", CHUNK - 1))?;
    let size = total?;
    if size < CHUNK * 2 || head.len() as u64 != CHUNK {
        return None;
    }
    let (tail, _) = get(format!("bytes={}-{}", size - CHUNK, size - 1))?;
    if tail.len() as u64 != CHUNK {
        return None;
    }
    Some((format!("{:016x}", hash_parts(size, &head, &tail)), size))
}

fn hash_parts(size: u64, head: &[u8], tail: &[u8]) -> u64 {
    let mut h = size;
    for part in [head, tail] {
        for c in part.chunks_exact(8) {
            h = h.wrapping_add(u64::from_le_bytes(c.try_into().unwrap()));
        }
    }
    h
}

pub fn list(target: &Target, hint: &VideoHint) -> Result<Vec<Sub>> {
    let Some(imdb) = &target.imdb else { return Ok(vec![]) };
    let base = opensubs_base();
    let id = match (target.season, target.episode) {
        (Some(s), Some(e)) => format!("series/{imdb}:{s}:{e}"),
        _ => format!("movie/{imdb}"),
    };
    let mut extra = Vec::new();
    if let Some(h) = &hint.hash {
        extra.push(format!("videoHash={h}"));
    }
    if let Some(sz) = hint.size {
        extra.push(format!("videoSize={sz}"));
    }
    if let Some(f) = &hint.filename {
        extra.push(format!("filename={}", urlencoding::encode(f)));
    }
    let url = if extra.is_empty() {
        format!("{base}/subtitles/{id}.json")
    } else {
        format!("{base}/subtitles/{id}/{}.json", extra.join("&"))
    };
    let v = get_json(&url)?;
    Ok(v.get("subtitles")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let txt = |k: &str| s.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let release = Some(txt("movieReleaseName")).filter(|x| !x.is_empty()).unwrap_or_else(|| txt("subtitleFileName"));
            Some(Sub {
                lang: s.get("lang")?.as_str()?.to_string(),
                url: s.get("url")?.as_str()?.to_string(),
                release,
                group: txt("releaseGroup"),
                format: txt("releaseFormat"),
                fps: s.get("fpsMilli").and_then(Value::as_f64).unwrap_or(0.0) / 1000.0,
                hash: s.get("m").and_then(Value::as_str) == Some("h"),
            })
        })
        .collect())
}

/// Tercih edilen dillerden her biri için en fazla `per_lang` altyazı: (dosya adı,
/// düzeltilmiş UTF-8 metin). Uygulamada bu iş sunucu çekirdeğinde yapılır.
pub fn fetch(target: &Target, langs: &[String], per_lang: usize, hint: &VideoHint) -> Result<Vec<(String, String)>> {
    if crate::uzak::etkin() {
        return crate::uzak::cagir(
            "altyazi/indir",
            json!({ "target": target, "langs": langs, "per_lang": per_lang, "hint": hint }),
        );
    }
    // İpuçlu istek başarısız olursa düz listeye dön
    let all = match list(target, hint) {
        Ok(v) if !v.is_empty() => v,
        _ => list(target, &VideoHint::default())?,
    };
    let tag = target.imdb.clone().unwrap_or_default()
        + &target.season.map(|s| format!("-s{s}")).unwrap_or_default()
        + &target.episode.map(|e| format!("e{e}")).unwrap_or_default();
    let mut all = all;
    all.extend(ek_kaynaklar(target, hint, langs));
    // Videoyla aynı kopyadan olanlar öne (aynı kopyanın altyazısı tam oturur;
    // sinema kaydı CAM/TS altyazıları sona). Eşitlikte sınırsız kaynak önce.
    all.sort_by_key(|s| (std::cmp::Reverse(s.uyum(hint)), s.url.starts_with("osc:")));
    let indir = |sub: &Sub| -> Option<String> {
        let bytes = match ek_indir(&sub.url, target) {
            Some(b) => b?,
            None => CLIENT.get(&sub.url).send().ok()?.bytes().ok()?.to_vec(),
        };
        (!bytes.is_empty()).then(|| fix_encoding(&bytes, &sub.lang.to_lowercase()))
    };
    // Zamanlaması güvenilir referans: videoyla aynı kopyanın altyazısı (dil fark etmez)
    let referans = hizalama_referansi(&all, hint, &indir);
    // Her dilden bir yedekle aday seç (bozuk/yarım dosya çıkarsa yerine geçer);
    // indirme ve hizalama paralel
    let langs: Vec<String> = langs.iter().map(|l| l.trim().to_lowercase()).collect();
    // OpenSubtitles.com'un günlük indirme hakkı az: yalnız videoyla aynı kopyanın
    // altyazısıysa ya da o dilde başka kaynaktan yeterli altyazı yoksa kullanılır
    let adaylar: Vec<&Sub> = langs
        .iter()
        .flat_map(|l| {
            let dil: Vec<&Sub> = all.iter().filter(|s| s.lang.to_lowercase() == *l).collect();
            let diger = dil.iter().filter(|s| !s.url.starts_with("osc:")).count();
            dil.into_iter()
                .filter(move |s| !s.url.starts_with("osc:") || s.uyum(hint) >= 100 || diger < per_lang)
                .take(per_lang + 1)
        })
        .collect();
    let hazir: Vec<Option<String>> = std::thread::scope(|sc| {
        let isler: Vec<_> = adaylar
            .iter()
            .map(|sub| {
                let (indir, referans) = (&indir, &referans);
                sc.spawn(move || {
                    let text = temizle(&indir(sub)?);
                    if parse_srt(&text).len() < 40 {
                        return None; // yarım ya da bozuk dosya
                    }
                    match referans.as_ref().filter(|_| sub.uyum(hint) < 100) {
                        Some(r) => Some(hizala_metin(r, &text).unwrap_or(text)),
                        None => Some(text),
                    }
                })
            })
            .collect();
        isler.into_iter().map(|h| h.join().ok().flatten()).collect()
    });
    let mut out = Vec::new();
    let mut gorulen = std::collections::HashSet::new();
    for lang in &langs {
        let mut i = 0;
        for (sub, text) in adaylar.iter().zip(&hazir) {
            let Some(text) = text else { continue };
            if sub.lang.to_lowercase() != *lang || i >= per_lang {
                continue;
            }
            // aynı altyazı iki kaynaktan (ya da Türkçe karakterli/karaktersiz) gelmiş
            // olabilir: zamanlamaları aynıysa aynıdır
            let ozet: String = parse_srt(text).iter().take(60).map(|c| format!("{:.1},", c.start)).collect();
            if !gorulen.insert(ozet) {
                continue;
            }
            out.push((format!("{tag}.{lang}.{i}.srt"), text.clone()));
            i += 1;
        }
    }
    Ok(out)
}

/// Altyazı sitelerinin başa/sona eklediği reklam satırlarını çıkarır.
pub fn temizle(srt: &str) -> String {
    const REKLAM: [&str; 9] =
        ["opensubtitles", "subtitles.org", "osdb.link", "subdl", "subscene", "addic7ed", "yts.", "www.", "http"];
    let norm = srt.replace("\r\n", "\n").replace('\r', "\n");
    let bloklar: Vec<&str> = norm.trim_start_matches('\u{feff}').split("\n\n").filter(|b| !b.trim().is_empty()).collect();
    let n = bloklar.len();
    let mut out = String::new();
    let mut no = 0;
    for (k, b) in bloklar.iter().enumerate() {
        let alt = b.to_lowercase();
        // yalnızca ilk ve son birkaç satırda: filmin içinde geçen adresleri silme
        if (k < 3 || k + 3 >= n) && REKLAM.iter().any(|r| alt.contains(r)) {
            continue;
        }
        let satirlar: Vec<&str> = b.lines().collect();
        let Some(i) = satirlar.iter().take(3).position(|l| l.contains("-->")) else { continue };
        no += 1;
        out.push_str(&format!("{no}\n{}\n\n", satirlar[i..].join("\n")));
    }
    if no == 0 {
        srt.to_string()
    } else {
        out
    }
}

/// SubDL ve OpenSubtitles.com (yalnız sunucu çekirdeğinde, anahtar varsa), paralel.
#[cfg(feature = "sunucu")]
fn ek_kaynaklar(target: &Target, hint: &VideoHint, langs: &[String]) -> Vec<Sub> {
    let mut l: Vec<String> = langs.iter().map(|x| x.trim().to_lowercase()).collect();
    if !l.iter().any(|x| x == "eng") {
        l.push("eng".into()); // hizalama referansı ve Türkçe (AI) için
    }
    std::thread::scope(|s| {
        let a = s.spawn(|| crate::altyazi_kaynak::subdl(target, &l));
        let b = s.spawn(|| crate::altyazi_kaynak::opensubtitles(target, hint, &l));
        let mut v = a.join().unwrap_or_default();
        v.extend(b.join().unwrap_or_default());
        v
    })
}
#[cfg(not(feature = "sunucu"))]
fn ek_kaynaklar(_target: &Target, _hint: &VideoHint, _langs: &[String]) -> Vec<Sub> {
    Vec::new()
}

#[cfg(feature = "sunucu")]
fn ek_indir(url: &str, target: &Target) -> Option<Option<Vec<u8>>> {
    crate::altyazi_kaynak::indir(url, target)
}
#[cfg(not(feature = "sunucu"))]
fn ek_indir(_url: &str, _target: &Target) -> Option<Option<Vec<u8>>> {
    None
}

/// Hizalamada kaynak olacak altyazı: dosya özeti eşleşmiş ya da yayın adı,
/// grubu ve kaynağı videoyla aynı olan (uyum ≥ 100). Önce İngilizce.
fn hizalama_referansi(all: &[Sub], hint: &VideoHint, indir: &dyn Fn(&Sub) -> Option<String>) -> Option<String> {
    if !cfg!(feature = "sunucu") {
        return None;
    }
    let mut aday: Vec<&Sub> = all.iter().filter(|s| s.uyum(hint) >= 100).collect();
    aday.sort_by_key(|s| (s.lang != "eng", std::cmp::Reverse(s.uyum(hint))));
    aday.into_iter().take(2).find_map(|s| indir(s))
}

/// Videonun içindeki altyazının zamanlarına (`c`) oturan altyazılar: her dilden en çok
/// `per_lang`, en iyisi önce. Uymayanlar (başka bölüm, yapım, kesim) verilmez. Hiç altyazı
/// ya da var olan Türkçelerden hiçbiri oturmadıysa `None`: karar sese kalır.
#[cfg(feature = "sunucu")]
pub fn oturan(c: &crate::icizler::Cizelge, target: &Target, langs: &[String], per_lang: usize, hint: &VideoHint) -> Option<Vec<(String, String)>> {
    use crate::icizler::Oturma;
    let dil = |ad: &str| ad.rsplit('.').nth(2).unwrap_or("").to_string();
    let ham = fetch(target, langs, 5, &VideoHint { hash: None, ..hint.clone() }).ok()?;
    let turkce_vardi = ham.iter().any(|x| dil(&x.0) == "tur");
    let uyan: Vec<_> = std::thread::scope(|s| {
        let isler: Vec<_> = ham
            .into_iter()
            .map(|(ad, metin)| {
                s.spawn(move || match crate::icizler::oturt(c, &metin) {
                    Oturma::Duzeldi { srt, uyum, .. } => Some((ad, srt, uyum)),
                    Oturma::Dogru(uyum) => Some((ad, metin, uyum)),
                    Oturma::Uymuyor => None,
                })
            })
            .collect();
        isler.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
    });
    let mut sonuc = Vec::new();
    for l in langs.iter().map(|l| l.trim().to_lowercase()) {
        let mut bu: Vec<_> = uyan.iter().filter(|x| dil(&x.0) == l).collect();
        // başı eksik ya da en iyiden belirgin kötü oturanlar sona
        let en = bu.iter().map(|x| x.2.tutan).fold(0.0, f64::max);
        let eksik = bu.iter().map(|x| x.2.bas_eksik).min().unwrap_or(0);
        bu.sort_by_key(|x| (x.2.tutan < en - 0.2, x.2.bas_eksik > eksik + 5));
        sonuc.extend(bu.into_iter().take(per_lang).map(|x| (x.0.clone(), x.1.clone())));
    }
    (!sonuc.is_empty() && sonuc.iter().any(|x| dil(&x.0) == "tur") == turkce_vardi).then_some(sonuc)
}

#[cfg(feature = "sunucu")]
fn hizala_metin(referans: &str, srt: &str) -> Option<String> {
    match crate::icizler::oturt(&crate::icizler::srt_cizelgesi(referans), srt) {
        crate::icizler::Oturma::Duzeldi { srt, en_cok, .. } => {
            eprintln!("altyazı oturtuldu: en çok {en_cok:.2} sn");
            Some(srt)
        }
        _ => None, // zaten doğru ya da referansla ilgisiz: ham hâli verilir
    }
}
#[cfg(not(feature = "sunucu"))]
fn hizala_metin(_referans: &str, _srt: &str) -> Option<String> {
    None
}

/// Altyazıları geçici klasöre yazar, dosya yollarını döndürür.
pub fn download(target: &Target, langs: &[String], per_lang: usize, hint: &VideoHint) -> Result<Vec<PathBuf>> {
    let files = fetch(target, langs, per_lang, hint)?;
    let dir = std::env::temp_dir().join("torbank-subs");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (name, text) in files {
        // sunucudan gelen ad yalnız dosya adı olsun
        let name: String = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_')).collect();
        let path = dir.join(name);
        if std::fs::write(&path, text.as_bytes()).is_ok() {
            out.push(path);
        }
    }
    Ok(out)
}

/// SRT satırı: zaman satırı, başlangıç saniyesi, metin.
#[derive(Debug, Clone)]
pub struct Cue {
    pub time: String,
    pub start: f64,
    pub text: String,
}

pub fn parse_srt(srt: &str) -> Vec<Cue> {
    static TIME: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"^\s*(\d{1,2}):(\d{2}):(\d{2})[,.](\d{1,3})\s*-->\s*\d{1,2}:\d{2}:\d{2}[,.]\d{1,3}").unwrap()
    });
    let srt = srt.replace("\r\n", "\n").replace('\r', "\n");
    let srt = srt.trim_start_matches('\u{feff}');
    let mut out = Vec::new();
    for block in srt.split("\n\n") {
        let lines: Vec<&str> = block.lines().collect();
        let Some(i) = lines.iter().take(3).position(|l| TIME.is_match(l)) else { continue };
        let c = TIME.captures(lines[i]).unwrap();
        let num = |k: usize| c[k].parse::<f64>().unwrap_or(0.0);
        let ms = &c[4];
        let start = num(1) * 3600.0 + num(2) * 60.0 + num(3) + num(4) / 10f64.powi(ms.len() as i32);
        let text = lines[i + 1..].join("\n").trim().to_string();
        out.push(Cue { time: lines[i].trim().to_string(), start, text });
    }
    out
}

pub fn write_srt(cues: &[Cue], texts: &[Option<String>]) -> String {
    let mut s = String::new();
    for (n, (c, t)) in cues.iter().zip(texts).enumerate() {
        let body = t.as_deref().unwrap_or(&c.text);
        s.push_str(&format!("{}\n{}\n{}\n\n", n + 1, c.time, body));
    }
    s
}

/// Çevirinin zamanlarını, çevrildiği altyazının (sonradan sese oturtulmuş) hâlinden alır.
/// Satır sayıları tutmuyorsa `None`.
pub fn zamani_aktar(kaynak: &str, ceviri: &str) -> Option<String> {
    let k = parse_srt(kaynak);
    let mut c = parse_srt(ceviri);
    if c.is_empty() || k.len() != c.len() {
        return None;
    }
    for (x, y) in c.iter_mut().zip(k) {
        x.time = y.time;
    }
    let bos = vec![None; c.len()];
    Some(write_srt(&c, &bos))
}

/// Bir parça satırı sunucuda çevirir (sunucu aynı parçayı önbellekten verir).
/// `onceki`: parçadan önceki satırlar [özgün, çeviri]; sahne ve hitap (sen/siz) tutsun diye.
fn translate_lines(backend: &str, onceki: &[[String; 2]], lines: &[String], title: &str) -> Result<Vec<String>> {
    let mut req = CLIENT
        .post(format!("{backend}/api/ai/translate"))
        .timeout(std::time::Duration::from_secs(120))
        .json(&serde_json::json!({ "lines": lines, "title": title, "onceki": onceki }));
    let tok = std::env::var("TORBANK_TOKEN").unwrap_or_else(|_| crate::uzak::jeton());
    if !tok.is_empty() {
        req = req.bearer_auth(tok);
    }
    let resp = req.send().map_err(|e| format!("sunucuya ulaşılamadı ({e})"))?;
    let status = resp.status();
    let v: Value = resp.json().map_err(|e| e.to_string())?;
    if !status.is_success() {
        let msg = v.get("error").and_then(Value::as_str).unwrap_or("bilinmeyen hata").to_string();
        return Err(if status.as_u16() == 401 { "giriş yapmalısın".into() } else { msg });
    }
    let out: Vec<String> = v
        .get("lines")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect())
        .unwrap_or_default();
    if out.len() != lines.len() {
        return Err("çeviri eksik geldi".into());
    }
    Ok(out)
}

/// Beklemekle geçmeyecek çeviri hatası (giriş, günlük sınır, aylık bütçe)
fn ceviri_kalici_hata(e: &str) -> bool {
    ["giriş", "sınır", "bütçe"].iter().any(|k| e.contains(k))
}

/// Altyazıyı parça parça Türkçeye çevirir. Sıradaki parça hep izlenen yerden (`konum`,
/// saniye) seçilir: kullanıcı sararsa çeviri de oraya atlar; en son baş taraf gelir.
/// Her ilerlemede o ana kadarki dosya `update` ile verilir. Çevrilmemiş satır boş
/// bırakılır, yabancı dilde satır hiç gösterilmez. `done` = hepsi bitti mi.
/// Geçici hatada (sunucu yeniden başlıyor, yoğunluk) parça birkaç kez yeniden denenir.
pub fn translate_progressive(
    backend: &str,
    srt: &str,
    title: &str,
    konum: impl Fn() -> f64 + Sync,
    update: impl Fn(String, bool) + Sync,
) -> Result<()> {
    parca_cevir(srt, konum, update, |o, l| translate_lines(backend, o, l, title), std::time::Duration::from_secs(1))
}

fn parca_cevir(
    srt: &str,
    konum: impl Fn() -> f64 + Sync,
    update: impl Fn(String, bool) + Sync,
    cevir: impl Fn(&[[String; 2]], &[String]) -> Result<Vec<String>> + Sync,
    ara: std::time::Duration,
) -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    const CHUNK: usize = 40;
    const DENEME: u32 = 6;
    const ONCEKI: usize = 8;
    let cues = parse_srt(srt);
    if cues.is_empty() {
        return Err("altyazı okunamadı".into());
    }
    let chunks: Vec<std::ops::Range<usize>> =
        (0..cues.len()).step_by(CHUNK).map(|i| i..(i + CHUNK).min(cues.len())).collect();
    let total = chunks.len();
    let bekleyen = std::sync::Mutex::new((0..total).collect::<Vec<usize>>());
    let sec = || {
        let t = konum() - 5.0;
        let mut b = bekleyen.lock().unwrap();
        // izlenen yer ve sonrası; kalmadıysa geriye doğru
        let i = b.iter().position(|&c| cues[chunks[c].end - 1].start >= t).or(b.len().checked_sub(1))?;
        Some(b.remove(i))
    };
    let texts = std::sync::Mutex::new(vec![None::<String>; cues.len()]);
    let dosya = |t: &[Option<String>]| {
        let t: Vec<Option<String>> = t.iter().map(|x| Some(x.clone().unwrap_or_default())).collect();
        write_srt(&cues, &t)
    };
    let yayin = std::sync::Mutex::new(());
    let finished = AtomicUsize::new(0);
    let error = std::sync::Mutex::new(None::<String>);
    let dur = || error.lock().unwrap().as_deref().is_some_and(ceviri_kalici_hata);
    std::thread::scope(|sc| {
        for _ in 0..4 {
            sc.spawn(|| {
                while let (false, Some(ci)) = (dur(), sec()) {
                    let r = chunks[ci].clone();
                    let idx: Vec<usize> = r.clone().filter(|&i| !cues[i].text.trim().is_empty()).collect();
                    let lines: Vec<String> = idx.iter().map(|&i| cues[i].text.clone()).collect();
                    let onceki: Vec<[String; 2]> = {
                        let t = texts.lock().unwrap();
                        (r.start.saturating_sub(ONCEKI)..r.start).map(|i| [cues[i].text.clone(), t[i].clone().unwrap_or_default()]).collect()
                    };
                    let mut res = if lines.is_empty() { Ok(vec![]) } else { cevir(&onceki, &lines) };
                    for d in 0..DENEME - 1 {
                        if !res.as_ref().is_err_and(|e| !ceviri_kalici_hata(e)) || dur() {
                            break;
                        }
                        std::thread::sleep(ara * (1 << d).min(10));
                        res = cevir(&onceki, &lines);
                    }
                    match res {
                        Ok(tr) => {
                            let t0 = konum();
                            // tek tek yayınlanır: geç kalan eski hâl yenisinin üstüne yazılmasın
                            let _y = yayin.lock().unwrap();
                            let mut t = texts.lock().unwrap();
                            for (&i, s) in idx.iter().zip(tr) {
                                t[i] = Some(s);
                            }
                            let n = finished.fetch_add(1, Ordering::SeqCst) + 1;
                            // ilk parça ve izlenen yerin parçası hemen, ötekiler 4'te bir
                            let simdi = cues[r.start].start - 60.0 <= t0 && t0 <= cues[r.end - 1].start + 5.0;
                            if n == 1 || simdi || n % 4 == 0 || n == total {
                                let s = dosya(&t);
                                drop(t);
                                update(s, n == total);
                            }
                        }
                        Err(e) => *error.lock().unwrap() = Some(e),
                    }
                }
            });
        }
    });
    match error.into_inner().unwrap() {
        Some(e) => {
            if finished.load(Ordering::SeqCst) > 0 {
                update(dosya(&texts.into_inner().unwrap()), true); // bir kısmı çevrildi
            }
            Err(e)
        }
        None => Ok(()),
    }
}

/// Tüm altyazıyı çevirip döndürür (indirilen filmin yanına konur). Eksik kalırsa hata.
pub fn cevir_tam(backend: &str, srt: &str, title: &str) -> Result<String> {
    let son = std::sync::Mutex::new(String::new());
    translate_progressive(backend, srt, title, || 0.0, |s, done| {
        if done {
            *son.lock().unwrap() = s;
        }
    })?;
    Ok(son.into_inner().unwrap())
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
    fn removes_ads() {
        let srt = "1\r\n00:00:01,000 --> 00:00:03,000\r\nSubtitles.org ile bugün bağlantı kurun\r\n\r\n2\r\n00:00:05,000 --> 00:00:06,000\r\nwww.site.com adresine bak\r\n\r\n3\n00:00:10,000 --> 00:00:11,000\nMerhaba\n\n4\n00:00:12,000 --> 00:00:13,000\nNasılsın\n\n5\n00:00:14,000 --> 00:00:15,000\nİyiyim\n\n6\n00:00:16,000 --> 00:00:17,000\nGüle güle\n\n7\n00:00:18,000 --> 00:00:19,000\nopensubtitles.org\n";
        let t = temizle(srt);
        assert!(!t.to_lowercase().contains("subtitles.org") && !t.contains("www."), "{t}");
        assert!(t.starts_with("1\n00:00:10,000 --> 00:00:11,000\nMerhaba"), "{t}");
        assert_eq!(parse_srt(&t).len(), 4);
    }

    fn uzun_srt(n: usize) -> String {
        (0..n).map(|i| format!("{}\n00:{:02}:{:02},000 --> 00:{:02}:{:02},900\nline {i}\n\n", i + 1, i / 60, i % 60, i / 60, i % 60)).collect()
    }

    #[test]
    fn ceviri_yabanci_satir_gostermez_ve_izlenen_yerden_baslar() {
        let cikan = std::sync::Mutex::new(Vec::<(String, bool)>::new());
        let sira = std::sync::Mutex::new(Vec::<String>::new());
        let cevir = |_: &[[String; 2]], l: &[String]| {
            sira.lock().unwrap().push(l[0].clone());
            Ok(l.iter().map(|x| x.replace("line", "satır")).collect())
        };
        super::parca_cevir(&uzun_srt(400), || 250.0, |s, d| cikan.lock().unwrap().push((s, d)), cevir, std::time::Duration::ZERO).unwrap();
        assert!(sira.lock().unwrap()[..4].contains(&"line 240".to_string()), "{:?}", sira.lock().unwrap());
        let c = cikan.lock().unwrap();
        assert!(c.iter().all(|(s, _)| !s.contains("line") && parse_srt(s).len() == 400));
        let (son, _) = c.iter().find(|(_, d)| *d).unwrap();
        assert_eq!(son.matches("satır").count(), 400);
    }

    #[test]
    fn ceviri_gecici_hatada_yeniden_dener_sinirda_durur() {
        let n = std::sync::Mutex::new(std::collections::HashMap::<String, u32>::new());
        let cevir = |_: &[[String; 2]], l: &[String]| {
            // her parçanın ilk iki denemesi boşa gider
            let mut n = n.lock().unwrap();
            let k = n.entry(l[0].clone()).or_default();
            *k += 1;
            if *k < 3 { Err("sunucuya ulaşılamadı".to_string()) } else { Ok(l.to_vec()) }
        };
        super::parca_cevir(&uzun_srt(200), || 0.0, |_, _| {}, cevir, std::time::Duration::ZERO).unwrap();
        let n = std::sync::atomic::AtomicUsize::new(0);
        let r = super::parca_cevir(&uzun_srt(2000), || 0.0, |_, _| {}, |_, _| {
            n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err("Bugünlük yapay zekâ sınırına ulaştın".to_string())
        }, std::time::Duration::ZERO);
        assert!(r.is_err() && n.load(std::sync::atomic::Ordering::SeqCst) <= 8);
    }

    /// Parça, kendisinden önceki satırları (varsa çevirisiyle) bağlam olarak alır
    #[test]
    fn ceviri_onceki_satirlari_gonderir() {
        let gelen = std::sync::Mutex::new(vec![]);
        let cevir = |o: &[[String; 2]], l: &[String]| {
            gelen.lock().unwrap().push((l[0].clone(), o.to_vec()));
            Ok(l.iter().map(|x| x.replace("line", "satır")).collect())
        };
        super::parca_cevir(&uzun_srt(400), || 0.0, |_, _| {}, cevir, std::time::Duration::ZERO).unwrap();
        for (ilk, o) in gelen.into_inner().unwrap() {
            let n: usize = ilk[5..].parse().unwrap();
            assert_eq!(o.len(), if n == 0 { 0 } else { 8 });
            assert!(o.last().is_none_or(|x| x[0] == format!("line {}", n - 1) && (x[1].is_empty() || x[1] == format!("satır {}", n - 1))));
        }
    }

    #[test]
    fn ceviri_duzeltilmis_zamani_alir() {
        let kaynak = "1\n00:00:06,040 --> 00:00:07,000\nHello\n\n2\n00:00:09,000 --> 00:00:10,000\nBye\n\n";
        let ceviri = "1\n00:00:01,040 --> 00:00:02,000\nMerhaba\n\n2\n00:00:04,000 --> 00:00:05,000\nGüle güle\n\n";
        let s = zamani_aktar(kaynak, ceviri).unwrap();
        assert!(s.contains("00:00:06,040 --> 00:00:07,000\nMerhaba"), "{s}");
        assert!(s.contains("00:00:09,000 --> 00:00:10,000\nGüle güle"), "{s}");
        assert!(zamani_aktar("", ceviri).is_none());
    }

    #[test]
    fn parses_and_writes_srt() {
        let srt = "1\r\n00:00:01,500 --> 00:00:03,000\r\nHello\r\nthere\r\n\r\n2\n00:01:00,000 --> 00:01:02,000\nBye\n";
        let c = parse_srt(srt);
        assert_eq!(c.len(), 2);
        assert!((c[0].start - 1.5).abs() < 1e-9);
        assert_eq!(c[0].text, "Hello\nthere");
        let out = write_srt(&c, &[Some("Merhaba".into()), None]);
        assert!(out.contains("1\n00:00:01,500 --> 00:00:03,000\nMerhaba\n") && out.contains("Bye"));
    }

    #[test]
    fn moviehash_sums_words() {
        let head = vec![1u8; 65536];
        let tail = vec![0u8; 65536];
        // 8192 kelime * 0x0101010101010101 + boyut
        let expect = 131072u64.wrapping_add(0x0101010101010101u64.wrapping_mul(8192));
        assert_eq!(hash_parts(131072, &head, &tail), expect);
    }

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

    /// Sunucu çekirdeğinin verdiği altyazılar (ağ gerekir): sıfırlanmış satır olmamalı.
    /// cargo test --no-default-features --features sunucu bozulmadan_gelir -- --ignored --nocapture
    #[cfg(feature = "sunucu")]
    #[test]
    #[ignore]
    fn bozulmadan_gelir() {
        let t = Target { title: "Dune: Part Two".into(), imdb: Some("tt15239678".into()), ..Default::default() };
        let h = VideoHint { filename: Some("Dune Part Two (2024) (BDRip 1080p HEVC HDR10 EAC3 Atmos) [OEP][F8D29A16].mkv".into()), ..Default::default() };
        for (ad, m) in fetch(&t, &["tur".into(), "eng".into()], 5, &h).unwrap() {
            let c = parse_srt(&m);
            let sifir = c.iter().filter(|c| c.start == 0.0).count();
            println!("{ad} {} satır, {:.1}–{:.1}, sıfır {sifir}", c.len(), c[0].start, c[c.len() - 1].start);
            assert!(sifir < 3);
        }
    }
}
