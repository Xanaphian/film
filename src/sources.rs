//! Kaynak bulma ve kalite sıralaması.
//! Önce TorBox'un kendi arama API'si, yedek olarak Torrentio kullanılır;
//! sonuçlar birleştirilir ve en yüksek kaliteli/anında açılan kaynak en üste çıkar.

use crate::catalog::Target;
use crate::http::{get_json, Result};
use crate::torbox::TorBox;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

fn torrentio_base() -> String {
    std::env::var("TORBANK_TORRENTIO").unwrap_or_else(|_| "https://torrentio.strem.fun".to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Source {
    pub hash: String,
    pub title: String,
    pub size: Option<u64>,
    pub seeders: Option<i64>,
    pub cached: bool,
    pub origin: String,
    /// Torrentio'nun önerdiği dosya adı (bölüm eşleştirmede yardımcı)
    pub filename: Option<String>,
    pub score: i64,
    #[serde(deserialize_with = "crate::http::sabit::liste")]
    pub tags: Vec<&'static str>,
    /// Ses dili ipucu: Some(true) Türkçe, Some(false) yalnızca başka dil (dublaj), None bilinmiyor
    pub audio_tr: Option<bool>,
    /// Addan ve bayraklardan okunan diller (ISO 639-1). "*": birden çok ses var. Boş: bilinmiyor
    #[serde(default)]
    pub sesler: Vec<String>,
}

impl Source {
    /// Orijinal sesi (`dil`) bulunması beklenir mi? Yalnız başka bir dile dublajlı görünen
    /// kopya (Alman dizisinin Rusçası) uygun değildir; dil yazmayan kopya orijinal sayılır.
    pub fn orijinal_olabilir(&self, dil: &str) -> bool {
        let dil = if dil == "cn" { "zh" } else { dil };
        self.sesler.is_empty() || self.sesler.iter().any(|s| s == dil || s == "*")
    }

    pub fn magnet(&self) -> String {
        format!(
            "magnet:?xt=urn:btih:{}&dn={}",
            self.hash,
            urlencoding::encode(&self.title)
        )
    }
}

/// Başlıktan kalite puanı ve etiketler.
pub fn score_title(title: &str) -> (i64, Vec<&'static str>) {
    let t = format!(" {} ", title.to_uppercase().replace(['.', '_', '[', ']', '(', ')'], " "));
    let has = |pats: &[&str]| pats.iter().any(|p| t.contains(p));
    let mut score = 0i64;
    let mut tags = Vec::new();

    if has(&[" 2160P ", " 4K ", " UHD "]) {
        score += 400;
        tags.push("4K");
    } else if has(&[" 1440P "]) {
        score += 260;
        tags.push("1440p");
    } else if has(&[" 1080P ", " 1080I "]) {
        score += 200;
        tags.push("1080p");
    } else if has(&[" 720P "]) {
        score += 100;
        tags.push("720p");
    } else if has(&[" 480P ", " 576P ", " SD "]) {
        score += 20;
        tags.push("SD");
    }

    if has(&[" REMUX ", " BDREMUX "]) {
        score += 120;
        tags.push("REMUX");
    } else if has(&[" BLURAY ", " BLU-RAY ", " BDRIP ", " BRRIP "]) {
        score += 50;
        tags.push("BluRay");
    } else if has(&[" WEB-DL ", " WEBDL ", " WEB "]) {
        score += 30;
        tags.push("WEB-DL");
    } else if has(&[" WEBRIP "]) {
        score += 15;
        tags.push("WEBRip");
    }

    if has(&[" IMAX "]) {
        score += 60;
        tags.push("IMAX");
    }
    if has(&[" DV ", " DOVI ", " DOLBY VISION ", " DOLBYVISION "]) {
        score += 40;
        tags.push("Dolby Vision");
    }
    if has(&[" HDR10+ ", " HDR10PLUS "]) {
        score += 35;
        tags.push("HDR10+");
    } else if has(&[" HDR ", " HDR10 "]) {
        score += 30;
        tags.push("HDR");
    }
    if has(&[" ATMOS "]) {
        score += 20;
        tags.push("Atmos");
    }
    if has(&[" TRUEHD ", " DTS-HD ", " DTS-X ", " DTSX ", " DTS-HD MA "]) {
        score += 20;
        tags.push("HD Ses");
    }
    if has(&[" X265 ", " H265 ", " H 265 ", " HEVC "]) {
        score += 5;
        tags.push("HEVC");
    }
    if has(&[" AV1 "]) {
        score += 5;
        tags.push("AV1");
    }
    if has(&[" CAM ", " HDCAM ", " TS ", " TELESYNC ", " HDTS ", " TC ", " SCR "]) {
        score -= 1000;
        tags.push("CAM");
    }
    (score, tags)
}

/// Torrentio açıklamasındaki bayrak emojilerinden ülke kodları ("TR", "RU"...).
pub fn flags(desc: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut prev: Option<char> = None;
    for c in desc.chars() {
        let u = c as u32;
        if (0x1F1E6..=0x1F1FF).contains(&u) {
            let l = char::from_u32(u - 0x1F1E6 + 'A' as u32).unwrap_or('?');
            match prev.take() {
                Some(p) => out.push(format!("{p}{l}")),
                None => prev = Some(l),
            }
        } else {
            prev = None;
        }
    }
    out
}

/// Başlık + açıklamadan Türkçe ses olup olmadığını tahmin eder. `yerli`: Türk yapımı.
///
/// Torrentio'nun bayrakları altyazı dillerini de sayar: 20-30 bayrağın arasındaki 🇹🇷
/// yabancı filmde çoğunlukla yalnız altyazıdır, tek başına Türkçe ses sayılmaz.
pub fn audio_turkish(title: &str, desc: &str, yerli: bool) -> Option<bool> {
    let duz = |s: &str| {
        let s = s.to_uppercase().replace(['.', '_', '[', ']', '(', ')', '-', '/', ',', '+', '~', '|'], " ");
        format!(" {} ", s.split_whitespace().collect::<Vec<_>>().join(" "))
    };
    let mut f = flags(desc);
    f.sort();
    f.dedup();
    let bayrak = f.iter().any(|x| x == "TR");
    let ad = duz(title);
    let t = duz(&format!("{title} {desc}"));
    let has = |pats: &[&str]| pats.iter().any(|p| t.contains(p));
    // adında altyazıdan söz ediliyorsa yalın "TR" altyazı dili olabilir
    let altyazi = [" SUB ", " SUBS ", " ESUB ", " ESUBS ", " SUBBED ", " SUBTITLES ", " ALTYAZI ", " ALTYAZILI "].iter().any(|p| ad.contains(p));
    let cift = has(&[" DUAL ", " MULTI AUDIO "]);
    let kesin = has(&[
        " DUBLAJ ", " DUBLAJLI ", " TRDUB ", " TR DUB ", " TURKISH DUB ", " TURKISH DUBBED ", " TURKISH AUDIO ",
        " TÜRKÇE SES ", " TURKCE SES ", " DUAL TR ", " DUAL TUR ", " DUAL TURKISH ", " TURG ", " TURKO ",
    ]);
    let yalin = has(&[" TR ", " TUR ", " TURKISH ", " TÜRKÇE ", " TURKCE "]);
    let az_dil = f.iter().all(|x| ["TR", "GB", "US"].contains(&x.as_str())) || (cift && f.len() <= 3);
    if kesin || (yalin && (yerli || !altyazi)) || (bayrak && (yerli || (az_dil && !altyazi))) {
        return Some(true);
    }
    if bayrak {
        return None;
    }
    let foreign_flag = f.iter().any(|x| x != "GB" && x != "US");
    let dub = has(&[
        " RUS ", " RU ", " MVO ", " DVO ", " AVO ", " LOSTFILM ", " RUTRACKER ", " NNMCLUB ", " KINOZAL ", " RUTOR ",
        " UKR ", " UA ", " DUBLADO ", " LATINO ", " CASTELLANO ", " ITA ", " FRENCH ", " VFF ", " GERMAN ", " ARABIC ",
        " PERSIAN ", " HINDI ",
    ]);
    if foreign_flag || dub {
        return Some(false);
    }
    None
}

/// Kopyanın adından ve (az sayıdaysa) bayraklarından ses dilleri.
pub fn sesler(title: &str, desc: &str) -> Vec<String> {
    const AD: &[(&str, &[&str])] = &[
        ("en", &["ENG", "ENGLISH"]), ("de", &["GERMAN", "GER", "DEUTSCH"]), ("ru", &["RUS", "RUSSIAN", "LOSTFILM"]),
        ("fr", &["FRENCH", "TRUEFRENCH", "FRE", "VFF", "VFQ", "VF"]), ("it", &["ITA", "ITALIAN"]),
        ("es", &["SPANISH", "SPA", "ESP", "CASTELLANO", "LATINO"]), ("pt", &["DUBLADO", "PORTUGUESE", "POR"]),
        ("tr", &["TURKISH", "TUR", "TÜRKÇE", "TURKCE", "DUBLAJ"]), ("ja", &["JAPANESE", "JPN", "JAP"]),
        ("ko", &["KOREAN", "KOR"]), ("zh", &["CHINESE", "CHI", "MANDARIN", "CANTONESE"]), ("hi", &["HINDI", "HIN"]),
        ("uk", &["UKR", "UKRAINIAN"]), ("pl", &["POLISH", "LEKTOR"]), ("fa", &["PERSIAN", "FARSI"]), ("ar", &["ARABIC"]),
        ("cs", &["CZECH", "CZE"]), ("hu", &["HUNGARIAN", "HUN"]), ("da", &["DANISH"]), ("sv", &["SWEDISH"]),
        ("no", &["NORWEGIAN"]), ("nl", &["DUTCH"]), ("fi", &["FINNISH"]), ("el", &["GREEK"]), ("he", &["HEBREW"]),
        ("*", &["DUAL", "MULTI", "ORIGINAL"]),
    ];
    const ULKE: &[(&str, &str)] = &[
        ("GB", "en"), ("US", "en"), ("DE", "de"), ("RU", "ru"), ("FR", "fr"), ("IT", "it"), ("ES", "es"), ("MX", "es"),
        ("PT", "pt"), ("BR", "pt"), ("TR", "tr"), ("JP", "ja"), ("KR", "ko"), ("CN", "zh"), ("TW", "zh"), ("HK", "zh"),
        ("IN", "hi"), ("UA", "uk"), ("PL", "pl"), ("CZ", "cs"), ("HU", "hu"), ("DK", "da"), ("SE", "sv"), ("NO", "no"),
        ("NL", "nl"), ("FI", "fi"), ("GR", "el"), ("IL", "he"), ("SA", "ar"), ("IR", "fa"),
    ];
    let buyuk = title.to_uppercase();
    let mut v: Vec<String> = buyuk
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|k| AD.iter().find(|(_, l)| l.contains(&k)).map(|(d, _)| d.to_string()))
        .collect();
    let bayrak = flags(desc);
    v.extend(bayrak.iter().filter_map(|b| ULKE.iter().find(|(u, _)| u == b).map(|(_, d)| d.to_string())));
    v.sort();
    v.dedup();
    v
}

/// Altyazılı izleme için: orijinal sesi olabilecek kopyalar. Hemen açılan böyle bir
/// kopya yoksa liste olduğu gibi döner (ad her zaman doğruyu söylemez, açılınca bakılır).
pub fn orijinal_sesli(list: &[Source], dil: &str) -> Vec<Source> {
    let v: Vec<Source> = list.iter().filter(|s| s.orijinal_olabilir(dil)).cloned().collect();
    if v.iter().any(|s| s.cached && !s.tags.contains(&"CAM")) {
        v
    } else {
        list.to_vec()
    }
}

/// Türk yapımı için: Türkçe sesli olanlar önce, başka dile dublajlılar hiç.
pub fn turkish_only(list: &[Source]) -> Vec<Source> {
    let mut v: Vec<Source> = list.iter().filter(|s| s.audio_tr != Some(false)).cloned().collect();
    v.sort_by_key(|s| (std::cmp::Reverse(s.audio_tr == Some(true)), std::cmp::Reverse(rank(s))));
    v
}

/// Yabancı yapımın Türkçe dublajlı (CAM olmayan) kopyaları, iyiden kötüye.
pub fn dublajli(list: &[Source], only_cached: bool) -> Vec<Source> {
    let mut v: Vec<Source> = list
        .iter()
        .filter(|s| s.audio_tr == Some(true) && !s.tags.contains(&"CAM") && (!only_cached || s.cached))
        .cloned()
        .collect();
    v.sort_by_key(|s| std::cmp::Reverse(rank(s)));
    v
}

static SEEDERS_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"👤\s*(\d+)").unwrap());
static SIZE_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"💾\s*([\d.]+)\s*(GB|MB|TB)").unwrap());

fn torrentio(target: &Target) -> Result<Vec<Source>> {
    let base = torrentio_base();
    let url = if let Some((kid, ep)) = &target.kitsu {
        format!("{base}/stream/anime/kitsu:{kid}:{ep}.json")
    } else if let (Some(imdb), Some(s), Some(e)) = (&target.imdb, target.season, target.episode)
    {
        format!("{base}/stream/series/{imdb}:{s}:{e}.json")
    } else if let Some(imdb) = &target.imdb {
        format!("{base}/stream/movie/{imdb}.json")
    } else {
        return Ok(vec![]);
    };
    let v = get_json(&url)?;
    let mut out = Vec::new();
    for st in v.get("streams").and_then(Value::as_array).into_iter().flatten() {
        let Some(hash) = st.get("infoHash").and_then(Value::as_str) else { continue };
        let desc = st.get("title").and_then(Value::as_str).unwrap_or("");
        let name = st.get("name").and_then(Value::as_str).unwrap_or("");
        let title = desc.lines().next().unwrap_or(desc).to_string();
        let seeders = SEEDERS_RE
            .captures(desc)
            .and_then(|c| c[1].parse().ok());
        let size = SIZE_RE.captures(desc).and_then(|c| {
            let n: f64 = c[1].parse().ok()?;
            let mult = match &c[2] {
                "TB" => 1e12,
                "GB" => 1e9,
                _ => 1e6,
            };
            Some((n * mult) as u64)
        });
        let filename = st
            .pointer("/behaviorHints/filename")
            .and_then(Value::as_str)
            .map(String::from);
        // Torrentio isim satırında çözünürlüğü verir ("Torrentio\n4k") — puana katılsın
        let full = format!("{title} {}", name.replace('\n', " "));
        let (score, tags) = score_title(&full);
        let audio_tr = audio_turkish(&title, &format!("{desc} {name}"), target.turkish);
        let sesler = sesler(&title, desc);
        out.push(Source {
            hash: hash.to_lowercase(),
            title,
            size,
            seeders,
            cached: false,
            origin: "Torrentio".into(),
            filename,
            score,
            tags,
            audio_tr,
            sesler,
        });
    }
    Ok(out)
}

fn torbox_search(tb: &TorBox, target: &Target) -> Result<Vec<Source>> {
    let Some(imdb) = &target.imdb else { return Ok(vec![]) };
    let list = tb.search_imdb(imdb, target.season, target.episode)?;
    Ok(list
        .into_iter()
        .filter(|t| !t.hash.is_empty())
        .map(|t| {
            let title = if t.raw_title.is_empty() { t.title.clone() } else { t.raw_title.clone() };
            let (score, tags) = score_title(&title);
            let audio_tr = audio_turkish(&title, "", target.turkish);
            let sesler = sesler(&title, "");
            Source {
                hash: t.hash.to_lowercase(),
                title,
                size: t.size.filter(|s| *s > 0),
                seeders: t.last_known_seeders,
                cached: t.cached.unwrap_or(false),
                origin: t.tracker.unwrap_or_else(|| "TorBox".into()),
                filename: None,
                score,
                tags,
                audio_tr,
                sesler,
            }
        })
        .collect())
}

/// Tüm kaynakları bul, birleştir, sırala. Hatalar uyarı olarak döner.
pub fn find(tb: &TorBox, target: &Target) -> (Vec<Source>, Vec<String>) {
    // Ortak hesapla aranıyorsa (kullanıcı anahtarı yok) bütün iş sunucu çekirdeğinde
    if crate::uzak::etkin() && tb.shared() {
        return match crate::uzak::cagir::<(Vec<Source>, Vec<String>)>("kaynak/bul", json!({ "target": target })) {
            Ok(x) => x,
            Err(e) => (vec![], vec![format!("Kaynak arama: {e}")]),
        };
    }
    let mut warnings = Vec::new();
    let (a, b) = std::thread::scope(|sc| {
        let h1 = sc.spawn(|| torbox_search(tb, target));
        let h2 = sc.spawn(|| torrentio(target));
        (h1.join().unwrap_or_else(|_| Err("panik".into())), h2.join().unwrap_or_else(|_| Err("panik".into())))
    });

    let mut by_hash: HashMap<String, Source> = HashMap::new();
    for (res, label) in [(a, "TorBox arama"), (b, "Torrentio")] {
        match res {
            Ok(list) => {
                for s in list {
                    by_hash
                        .entry(s.hash.clone())
                        .and_modify(|e| {
                            e.cached |= s.cached;
                            e.seeders = e.seeders.max(s.seeders);
                            e.size = e.size.or(s.size);
                            if e.filename.is_none() {
                                e.filename = s.filename.clone();
                            }
                            // biri Türkçe ses buldu ise o geçerli (ötekinin açıklaması eksik olabilir)
                            if e.audio_tr.is_none() || s.audio_tr == Some(true) {
                                e.audio_tr = s.audio_tr;
                            }
                            e.sesler.extend(s.sesler.iter().cloned());
                            e.sesler.sort();
                            e.sesler.dedup();
                            if s.score > e.score {
                                e.score = s.score;
                                e.tags = s.tags.clone();
                            }
                        })
                        .or_insert(s);
                }
            }
            Err(e) => warnings.push(format!("{label}: {e}")),
        }
    }

    // Torrentio'dan gelenlerin önbellek durumunu TorBox'a sor
    let unknown: Vec<String> = by_hash.values().filter(|s| !s.cached).map(|s| s.hash.clone()).collect();
    if !unknown.is_empty() {
        match tb.check_cached(&unknown) {
            Ok(cached) => {
                for h in cached {
                    if let Some(s) = by_hash.get_mut(&h) {
                        s.cached = true;
                    }
                }
            }
            Err(e) => warnings.push(format!("Önbellek kontrolü: {e}")),
        }
    }

    let mut list: Vec<Source> = by_hash.into_values().collect();
    list.sort_by_key(|s| std::cmp::Reverse(rank(s)));
    (list, warnings)
}

/// Sıralama: anında açılan > kalite > boyut > seed.
pub fn rank(s: &Source) -> (bool, i64, u64, i64) {
    (s.cached, s.score, s.size.unwrap_or(0) / 100_000_000, s.seeders.unwrap_or(0))
}

/// Akışa uygunluk: kalite puanı, çok büyük dosyada (takılabilir) ve AV1'de düşer
/// (eski ekran kartları AV1'i çözemiyor: 4K'da film geç açılıp kare atlıyor).
pub fn akis_puani(s: &Source) -> i64 {
    let buyuk = s.size.unwrap_or(0) > 40_000_000_000;
    s.score - if buyuk { 150 } else { 0 } - if s.tags.contains(&"AV1") { 150 } else { 0 }
}

/// Akış için "en mantıklı" sürüm: hemen açılan, CAM olmayan, kalite sınırına uyan
/// ve çok büyük olmayan (40 GB üstü takılabilir) en kaliteli kaynak.
pub fn best<'a>(list: &'a [Source], ok: impl Fn(&Source) -> bool, only_cached: bool) -> Option<&'a Source> {
    let usable = |s: &&Source| !s.tags.contains(&"CAM") && (!only_cached || s.cached);
    let pick = |pool: Vec<&'a Source>| pool.into_iter().max_by_key(|s| (s.cached, akis_puani(s), s.seeders.unwrap_or(0)));
    let all: Vec<&Source> = list.iter().filter(usable).collect();
    pick(all.iter().copied().filter(|s| ok(s)).collect())
        .or_else(|| pick(all))
        .or_else(|| list.first())
}

/// Kalite sınıfı (çözünürlük + HDR): alternatifleri sadeleştirmek için.
pub fn quality_class(s: &Source) -> String {
    let res = s.tags.iter().find(|x| ["4K", "1440p", "1080p", "720p", "SD"].contains(x)).copied().unwrap_or("?");
    let hdr = if s.tags.contains(&"Dolby Vision") {
        " Dolby Vision"
    } else if s.tags.contains(&"HDR10+") || s.tags.contains(&"HDR") {
        " HDR"
    } else {
        ""
    };
    format!("{res}{hdr}")
}

/// Seçilebilecek kaliteler, iyiden kötüye: (sınıfı, hemen açılan kopyası var mı).
pub fn kaliteler<'a>(list: impl IntoIterator<Item = &'a Source>, only_cached: bool) -> Vec<(String, bool)> {
    const SIRA: [&str; 5] = ["4K", "1440p", "1080p", "720p", "SD"];
    let mut out: Vec<(String, bool)> = vec![];
    for s in list.into_iter().filter(|s| !s.tags.contains(&"CAM") && (!only_cached || s.cached)) {
        let k = quality_class(s);
        match out.iter_mut().find(|x| x.0 == k) {
            Some(x) => x.1 |= s.cached,
            None if !k.starts_with('?') => out.push((k, s.cached)),
            None => {}
        }
    }
    out.sort_by_key(|(k, _)| (SIRA.iter().position(|x| k.starts_with(x)), std::cmp::Reverse(k.len())));
    out
}

pub fn human_size(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else {
        format!("{:.0} MB", b / 1e6)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orijinal_ses_secimi() {
        let s = |ad: &str, aciklama: &str, cached: bool| {
            let (score, tags) = score_title(ad);
            Source { hash: ad.into(), title: ad.into(), size: None, seeders: None, cached, origin: String::new(), filename: None, score, tags, audio_tr: None, sesler: sesler(ad, aciklama) }
        };
        let rus = s("Dark.S01.2160p.RUS.LostFilm", "", true);
        let alman = s("Dark.S01.GERMAN.1080p.WEB", "", true);
        let cift = s("Dark.S01.DUAL.RUS.1080p", "", true);
        let sade = s("Dark.S01.1080p.NF.WEB-DL", "", true);
        let bayrakli = s("Dark S01 1080p", "👤 5 🇷🇺 / 🇩🇪", true);
        assert!(!rus.orijinal_olabilir("de") && rus.orijinal_olabilir("ru"));
        for k in [&alman, &cift, &sade, &bayrakli] {
            assert!(k.orijinal_olabilir("de"), "{}", k.title);
        }
        let l = [rus.clone(), alman];
        assert_eq!(orijinal_sesli(&l, "de").len(), 1);
        // hemen açılan uygun kopya yoksa liste olduğu gibi kalır
        assert_eq!(orijinal_sesli(&[rus, s("Dark.GERMAN.720p", "", false)], "de").len(), 2);
    }

    #[test]
    fn remux_4k_beats_1080p() {
        let (a, ta) = score_title("Dune.Part.Two.2024.2160p.UHD.BluRay.REMUX.DV.HDR.TrueHD.Atmos.7.1-FGT");
        let (b, _) = score_title("Dune.Part.Two.2024.1080p.WEB-DL.x264");
        assert!(a > b);
        assert!(ta.contains(&"4K") && ta.contains(&"REMUX") && ta.contains(&"Dolby Vision"));
    }

    fn src(hash: &str, title: &str, cached: bool, gb: u64) -> Source {
        let (score, tags) = score_title(title);
        Source { hash: hash.into(), title: title.into(), size: Some(gb * 1_000_000_000), seeders: Some(10), cached, origin: String::new(), filename: None, score, tags, audio_tr: None, sesler: vec![] }
    }

    #[test]
    fn best_prefers_cached_and_streamable() {
        let list = vec![
            src("a", "Movie 2160p REMUX DV", true, 80),
            src("b", "Movie 2160p WEB-DL DV", true, 20),
            src("c", "Movie 2160p REMUX DV IMAX", false, 70),
            src("d", "Movie 1080p WEB-DL", true, 4),
        ];
        assert_eq!(best(&list, |_| true, false).unwrap().hash, "b");
        let av1 = [src("e", "Movie 2160p BluRay AV1 HDR10 TrueHD", true, 20), src("f", "Movie 2160p BluRay REMUX HEVC HDR", true, 60)];
        assert_eq!(best(&av1, |_| true, true).unwrap().hash, "f");
        assert_eq!(kaliteler(&list, true), vec![("4K Dolby Vision".to_string(), true), ("1080p".to_string(), true)]);
    }

    #[test]
    fn detects_turkish_and_dubbed() {
        assert_eq!(audio_turkish("Poyraz.Karayel.S01E01.1080p.WEB-DL", "👤 5 💾 2 GB ⚙️ RuTracker\n🇷🇺", true), Some(false));
        assert_eq!(audio_turkish("Poyraz Karayel S01E01 720p TR", "", true), Some(true));
        assert_eq!(audio_turkish("Poyraz.Karayel.S01E01.720p", "🇹🇷", true), Some(true));
        assert_eq!(audio_turkish("Poyraz.Karayel.S01E01.720p", "👤 3", true), None);
        assert_eq!(audio_turkish("Kulup.S01E01.1080p.NF.WEB-DL", "🇬🇧 / 🇩🇪 / 🇫🇷 / 🇪🇸 / 🇹🇷", true), Some(true));
        assert_eq!(flags("🇬🇧 / 🇷🇺"), vec!["GB", "RU"]);
    }

    #[test]
    fn dublaj_ile_altyaziyi_ayirir() {
        let ses = |t: &str, d: &str| audio_turkish(t, d, false);
        // gerçek kopya adları
        assert_eq!(ses("The Prestige 2006 1080p DUAL NF WEB-DL x264 EAC3 5 1 - HdT", "Dual Audio / 🇬🇧 / 🇹🇷"), Some(true));
        assert_eq!(ses("Interstellar (2014) 2160p MAX WEB-DL [EN-TR] DDP5.1 H.265-TURG", ""), Some(true));
        assert_eq!(ses("Home.Alone.1990.Turkish.DVDRiP.x264-WaLMaRT", "🇹🇷"), Some(true));
        assert_eq!(ses("Resident Evil 2026 1080p DUAL [TUR+ENG] AMZN WEB-DL x264 EAC3 5.1 - HdT", "Dual Audio / 🇬🇧 / 🇹🇷"), Some(true));
        // çok dilli altyazı
        assert_eq!(ses("Steps.2026.1080p.10bit.WEBRip.6CH.x265.HEVC-PSA", "🇬🇧 / 🇯🇵 / 🇷🇺 / 🇮🇹 / 🇵🇹 / 🇹🇷 / 🇸🇦"), None);
        assert_eq!(ses("Toy.Story.5.2026.2160p.MULTi.DDP5.1-BTM", "Multi Audio / 🇬🇧 / 🇵🇹 / 🇪🇸 / 🇫🇷 / 🇹🇷"), None);
        assert_eq!(ses("Klaus (2019) English 720p HDRip x264 ESubs 800MB - TR", ""), None);
        assert_eq!(ses("Hope 2026 MUBi 1080p WEB-DL DDP5 1 H 264-MiRA", "🇰🇷 / 🇹🇷"), None);
    }

    #[test]
    fn dublajli_kopyalar() {
        let mut a = src("a", "Movie 1080p WEB-DL DUAL", true, 4);
        let mut c = src("c", "Movie Turkish Dubbed HDCAM", true, 4);
        let mut d = src("d", "Movie 2160p DUAL", false, 9);
        for s in [&mut a, &mut c, &mut d] {
            s.audio_tr = Some(true);
        }
        let l = vec![src("b", "Movie 2160p REMUX", true, 20), d, c, a];
        assert_eq!(dublajli(&l, false).iter().map(|s| s.hash.as_str()).collect::<Vec<_>>(), ["a", "d"]);
        assert_eq!(dublajli(&l, true).len(), 1);
    }

    #[test]
    fn imax_bonus_and_cam_penalty() {
        let (a, t) = score_title("Oppenheimer 2023 IMAX 2160p WEB-DL");
        let (b, _) = score_title("Oppenheimer 2023 2160p WEB-DL");
        assert!(a > b && t.contains(&"IMAX"));
        let (c, _) = score_title("Oppenheimer 2023 HDCAM");
        assert!(c < 0);
    }
}
