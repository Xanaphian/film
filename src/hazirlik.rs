//! Önceden hazırlık: film sayfası açıkken oynatılacak kopyanın bağlantısı ve altyazısı
//! arka planda alınır, "İzle"ye basınca yalnız oynatıcı açılır. Aynı kalitedeki kopyalardan
//! altyazısı uyan (içinde Türkçe altyazı olan ya da altyazısı aynı yayından gelen) öne alınır.
//!
//! Yalnız TorBox'ta hazır duran kopyalar için çalışır; sayfaya bakmak indirme başlatmaz.

use crate::app::target_key;
use crate::catalog::Target;
use crate::config::Config;
use crate::http::Result;
use crate::play::{altyazi_indir, base_name, pick_file, GecAltyazi};
use crate::sources::{self, Source};
use crate::subs::VideoHint;
use crate::torbox::TorBox;
use once_cell::sync::Lazy;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Sayfada bu kadar durulmadan hazırlık başlamaz (hızlı gezinen kullanıcı istek üretmesin)
const BEKLE: Duration = Duration::from_millis(1200);
/// Hazır bağlantı bu süreden sonra yeniden alınır
const OMUR: Duration = Duration::from_secs(45 * 60);
/// TorBox hesabı ortak: saatte en çok bu kadar kopya önceden hazırlanır
const SAATLIK: usize = 30;
/// Bir yapımda içine bakılan kopya sayısı
const BAKILAN: usize = 3;

/// Altyazının kopyaya uyumu (büyük olan iyi)
pub const ICINDE_TR: u8 = 3;
pub const AYNI_YAYIN: u8 = 2;
pub const ICINDE_ZAMAN: u8 = 1;

type Puanlar = HashMap<String, u8>;

#[derive(Clone)]
pub struct Baglanti {
    pub url: String,
    pub filename: String,
    zaman: Instant,
}

type Hucre<T> = Arc<OnceLock<T>>;

static BAGLANTI: Lazy<Mutex<HashMap<String, Hucre<Result<Baglanti>>>>> = Lazy::new(Default::default);
static ALTYAZI: Lazy<Mutex<HashMap<String, (Instant, Hucre<GecAltyazi>)>>> = Lazy::new(Default::default);
static PUAN: Lazy<Mutex<HashMap<String, Puanlar>>> = Lazy::new(Default::default);
static SON: Lazy<Mutex<String>> = Lazy::new(Default::default);
static NESIL: AtomicU64 = AtomicU64::new(0);
static EKLENEN: Lazy<Mutex<Vec<Instant>>> = Lazy::new(Default::default);
/// Bölüm kartının üstünde durunca bulunan kopyalar: tıklanınca yeniden aranmaz
static KAYNAK: Lazy<Mutex<HashMap<String, (Instant, Vec<Source>, Vec<String>)>>> = Lazy::new(Default::default);
/// Bir bölümün kopya listesi bu kadar süre geçerli sayılır
const KAYNAK_OMUR: Duration = Duration::from_secs(10 * 60);

fn kilit<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn anahtar(target: &Target, hash: &str) -> String {
    format!("{}|{}", target_key(target), hash.to_lowercase())
}

/// Deneme sürümünde ne kadar sürdüğü geçici klasördeki dosyaya yazılır.
pub fn kayit(s: &str) {
    if cfg!(feature = "deneme") {
        use std::io::Write;
        let p = std::env::temp_dir().join("naphian-test.log");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            // tek yazışta: aynı anda yazan işlerin satırları karışmasın
            let _ = f.write_all(format!("{} {s}\n", crate::history::now()).as_bytes());
        }
    }
}

// ---------------------------------------------------------------- kopya seçimi

fn hdr(s: &Source) -> bool {
    ["Dolby Vision", "HDR10+", "HDR"].iter().any(|t| s.tags.contains(t))
}

fn cozunurluk(s: &Source) -> Option<&'static str> {
    s.tags.iter().copied().find(|t| ["4K", "1440p", "1080p", "720p", "SD"].contains(t))
}

/// En iyi kopyayla aynı çözünürlükte, kalitesi ona yakın ve hemen açılan kopyalar, iyiden kötüye.
fn yakinlar<'a>(list: &'a [Source], en_iyi: &'a Source, ok: impl Fn(&Source) -> bool) -> Vec<&'a Source> {
    let mut v: Vec<&Source> = list
        .iter()
        .filter(|s| {
            s.cached
                && !s.tags.contains(&"CAM")
                && ok(s)
                && cozunurluk(s) == cozunurluk(en_iyi)
                && (hdr(s) || !hdr(en_iyi))
                && sources::akis_puani(s) + 120 >= sources::akis_puani(en_iyi)
        })
        .collect();
    v.sort_by_key(|s| std::cmp::Reverse((sources::akis_puani(s), s.seeders.unwrap_or(0))));
    v
}

fn sec_puanla(list: &[Source], ok: impl Fn(&Source) -> bool, only_cached: bool, puan: &Puanlar) -> Option<Source> {
    let b = sources::best(list, &ok, only_cached)?;
    let p = |s: &Source| puan.get(&s.hash.to_lowercase()).copied().unwrap_or(0);
    if !b.cached || puan.is_empty() {
        return Some(b.clone());
    }
    // eşitlikte `best`in seçtiği kalır
    yakinlar(list, b, ok).into_iter().fold(b, |x, s| if p(s) > p(x) { s } else { x }).clone().into()
}

/// `sources::best` gibi; altyazılı izlerken yakın kalitedekilerden altyazısı uyan seçilir.
pub fn sec(list: &[Source], ok: impl Fn(&Source) -> bool, only_cached: bool, target: &Target) -> Option<Source> {
    let puan = kilit(&PUAN).get(&target_key(target)).cloned().unwrap_or_default();
    sec_puanla(list, ok, only_cached, &puan)
}

// ---------------------------------------------------------------- bağlantı

fn butce() -> bool {
    let mut v = kilit(&EKLENEN);
    v.retain(|t| t.elapsed() < Duration::from_secs(3600));
    if v.len() >= SAATLIK {
        return false;
    }
    v.push(Instant::now());
    true
}

fn baglanti_al(tb: &TorBox, target: &Target, s: &Source) -> Result<Baglanti> {
    baglanti_al_(tb, target, s, false)
}

/// `istendi`: kullanıcı seçti ya da "İzle"ye bastı, saatlik hazırlık sınırı uygulanmaz.
fn baglanti_al_(tb: &TorBox, target: &Target, s: &Source, istendi: bool) -> Result<Baglanti> {
    if !s.cached {
        return Err("kopya TorBox'ta hazır değil".into());
    }
    let k = anahtar(target, &s.hash);
    let h = {
        let mut m = kilit(&BAGLANTI);
        let eski = m.get(&k).is_some_and(|h| h.get().is_some_and(|r| r.as_ref().map_or(true, |b| b.zaman.elapsed() > OMUR)));
        if eski {
            m.remove(&k);
        }
        m.entry(k).or_default().clone()
    };
    // aynı kopyayı iki iş birden isterse ikincisi birincinin sonucunu bekler
    h.get_or_init(|| {
        if !butce() && !istendi {
            return Err("saatlik hazırlık sınırı".into());
        }
        let t0 = Instant::now();
        let id = tb.add_magnet(&s.magnet(), &s.hash)?;
        let t = tb.torrent(id)?;
        if !t.ready() || t.files.is_empty() {
            return Err("kopya hazır değil".into());
        }
        let f = pick_file(&t.files, target, s.filename.as_deref()).ok_or("oynatılabilir dosya yok")?;
        let url = tb.stream_link(id, f.id)?;
        kayit(&format!("bağlantı {} ms · {}", t0.elapsed().as_millis(), base_name(f)));
        Ok(Baglanti { url, filename: base_name(f), zaman: Instant::now() })
    })
    .clone()
}

/// Birlikte izlemede sıradaki film: misafir de aynı adresten hazırlanır.
pub fn adres(tb: &TorBox, target: &Target, s: &Source) -> Option<String> {
    baglanti_al_(tb, target, s, true).ok().map(|b| b.url)
}

/// Kopyanın bağlantısı alındı mı (hazırlık başlamadıysa ya da sürüyorsa false, olmadıysa true).
pub fn bitti(target: &Target, hash: &str) -> bool {
    kilit(&BAGLANTI).get(&anahtar(target, hash)).is_some_and(|h| h.get().is_some())
}

/// "İzle"ye basıldı: kopya hazırsa (ya da hazırlanıyorsa, bitince) bağlantısı.
pub fn hazir_baglanti(target: &Target, hash: &str) -> Option<Baglanti> {
    let h = kilit(&BAGLANTI).get(&anahtar(target, hash)).cloned()?;
    let b = h.wait_hazir()?;
    (b.zaman.elapsed() < OMUR).then_some(b)
}

trait Bekle {
    fn wait_hazir(&self) -> Option<Baglanti>;
}

impl Bekle for Hucre<Result<Baglanti>> {
    /// Hazırlık sürüyorsa en çok 15 saniye bekler.
    fn wait_hazir(&self) -> Option<Baglanti> {
        let t0 = Instant::now();
        loop {
            if let Some(r) = self.get() {
                return r.clone().ok();
            }
            if t0.elapsed() > Duration::from_secs(15) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

// ---------------------------------------------------------------- dublaj, daha iyi görüntüyle

/// Dublaj yalnız düşük kalitede varken: görüntü daha iyi kopyadan, Türkçe ses dublajlı
/// kopyadan. Oynatıcı sesi ayrı dosya olarak ekler, sunucunun ölçtüğü kadar kaydırır.
#[derive(Clone)]
pub struct Birlesik {
    pub url: String,
    pub filename: String,
    pub hash: String,
    /// Görüntü kopyasının kalitesi ("4K", "1080p")
    pub kalite: String,
    pub ses: crate::birlikte::DisSes,
    zaman: Instant,
}

/// Görüntü kopyasının kalitesi ve ölçümün sonucu (sürerken boş)
static BIRLESIK: Lazy<Mutex<HashMap<String, (String, Hucre<Option<Birlesik>>)>>> = Lazy::new(Default::default);

/// Film sayfasında elle seçilen kalite: yapım → görüntünün kalite sınıfı. Boşsa dublajlı
/// kopyanın kendi görüntüsü istendi; kayıt yoksa en iyisi kendiliğinden bulunur.
static ISTENEN: Lazy<Mutex<HashMap<String, String>>> = Lazy::new(Default::default);

fn yapim(t: &Target) -> String {
    format!("{:?}|{:?}|{}", t.imdb, t.kitsu.as_ref().map(|k| &k.0), t.title)
}

pub fn goruntu_iste(target: &Target, sinif: Option<String>) {
    let mut m = kilit(&ISTENEN);
    match sinif {
        Some(s) => m.insert(yapim(target), s),
        None => m.remove(&yapim(target)),
    };
}

fn istenen(target: &Target) -> Option<String> {
    kilit(&ISTENEN).get(&yapim(target)).cloned()
}

fn birlesik_anahtar(target: &Target, hash: &str) -> String {
    format!("{}|{}", anahtar(target, hash), istenen(target).unwrap_or_else(|| "*".into()))
}

pub fn duzey(s: &Source) -> u8 {
    match s.tags.iter().find_map(|t| ["SD", "720p", "1080p", "1440p", "4K"].iter().position(|x| x == t)) {
        Some(i) => i as u8,
        None => 2, // yazmıyorsa 1080p sayılır
    }
}

/// Denenecek görüntü kopyaları: iyi olan önce, seçim varsa yalnız o kaliteden.
fn goruntu_kopyalari(list: &[Source], ses: &Source, cfg: &Config, istenen: Option<&str>) -> Vec<Source> {
    let mut kalan = list.to_vec();
    let mut out: Vec<Source> = vec![];
    // bir kopya dublajla aynı kurgu değilse (uzun sürüm gibi) sıradakine bakılır
    while out.len() < 3 {
        let uygun = |s: &Source| istenen.map_or_else(|| cfg.quality_ok(&s.tags), |k| sources::quality_class(s) == k);
        let Some(g) = goruntu_kopyasi(&kalan, ses, uygun) else { break };
        kalan.retain(|s| s.hash != g.hash);
        // kendiliğinden seçilirken kalite düşürülmez: 4K uymazsa başka bir 4K
        if istenen.is_none() && out.first().is_some_and(|x| duzey(x) != duzey(&g)) {
            break;
        }
        out.push(g);
    }
    out
}

/// Dublajlı kopyadan daha yüksek çözünürlüklü, hemen açılan en iyi kopya.
pub fn goruntu_kopyasi(list: &[Source], ses: &Source, ok: impl Fn(&Source) -> bool) -> Option<Source> {
    let d = duzey(ses);
    let havuz: Vec<Source> = list
        .iter()
        .filter(|s| s.cached && s.hash != ses.hash && duzey(s) > d && !s.tags.contains(&"CAM") && ok(s))
        .cloned()
        .collect();
    // yalnız Dolby Vision olan (HDR10'u olmayan) kopyanın renkleri bazı ekranlarda bozuk çıkar
    let renk_iyi: Vec<Source> = havuz.iter().filter(|s| !s.tags.contains(&"Dolby Vision") || s.tags.contains(&"HDR")).cloned().collect();
    let l = if renk_iyi.is_empty() { havuz } else { renk_iyi };
    sources::best(&l, |_| true, true).filter(|s| s.cached).cloned()
}

/// Arka planda çağrılır (bekletir): görüntü kopyası bulunur, iki bağlantı alınır, sunucu
/// iki sesin arasındaki farkı ölçer. Uymayan kopyalarda sonuç yok, dublajlı kopya oynar.
pub fn birlesik_hazirla(tb: &TorBox, cfg: &Config, target: &Target, ses: &Source, list: &[Source]) {
    if !target.dublaj() || crate::backend::token().is_empty() {
        return;
    }
    let istek = istenen(target);
    let mut adaylar = match istek.as_deref() {
        Some("") => return,
        x => goruntu_kopyalari(list, ses, cfg, x),
    };
    // seçilen kalite bu bölümde yoksa (sıradaki bölüm) en iyisi
    if adaylar.is_empty() && istek.is_some() {
        adaylar = goruntu_kopyalari(list, ses, cfg, None);
    }
    let Some(kalite) = adaylar.first().map(sources::quality_class) else { return };
    let k = birlesik_anahtar(target, &ses.hash);
    let h = {
        let mut m = kilit(&BIRLESIK);
        // olumsuz sonuç yeniden istenince bir daha denenir: o an okunamamış olabilir
        let eski = m.get(&k).is_some_and(|(_, h)| h.get().is_some_and(|b| b.as_ref().is_none_or(|b| b.zaman.elapsed() > OMUR)));
        if eski {
            m.remove(&k);
        }
        m.entry(k.clone()).or_insert_with(|| (kalite.to_string(), Default::default())).1.clone()
    };
    h.get_or_init(|| {
        adaylar.iter().find_map(|g| {
            let t0 = Instant::now();
            let (sb, gb) = std::thread::scope(|sc| {
                let a = sc.spawn(|| baglanti_al_(tb, target, ses, istek.is_some()));
                let b = sc.spawn(|| baglanti_al_(tb, target, g, istek.is_some()));
                (a.join().ok().and_then(Result::ok), b.join().ok().and_then(Result::ok))
            });
            let (sb, gb) = (sb?, gb?);
            match crate::backend::ses_birlestir(&gb.url, &sb.url) {
                Ok((kayma, iz)) => {
                    kayit(&format!("dublaj {kalite} görüntüyle: kayma {kayma:+.3} sn, {} ms", t0.elapsed().as_millis()));
                    let ses = crate::birlikte::DisSes { url: sb.url, kayma, iz };
                    Some(Birlesik { url: gb.url, filename: gb.filename, hash: g.hash.clone(), kalite: kalite.clone(), ses, zaman: Instant::now() })
                }
                Err(e) => {
                    kayit(&format!("dublaj {kalite} görüntüyle olmadı: {e} · {}", gb.filename));
                    None
                }
            }
        })
    });
}

/// Dublajın daha iyi görüntüyle birleştirilmesi ne durumda
#[derive(Clone, Copy, PartialEq)]
pub enum Asama {
    Suruyor,
    Hazir,
    Olmadi,
}

/// Film sayfası için: dublaj hangi kalitede görüntüyle oynayacak, hazır mı.
pub fn birlesik_durum(target: &Target, hash: &str) -> Option<(String, Asama)> {
    let k = birlesik_anahtar(target, hash);
    let m = kilit(&BIRLESIK);
    let (kalite, h) = m.get(&k)?;
    match h.get() {
        Some(None) => Some((kalite.clone(), Asama::Olmadi)),
        Some(Some(b)) => (b.zaman.elapsed() < OMUR).then(|| (kalite.clone(), Asama::Hazir)),
        None => Some((kalite.clone(), Asama::Suruyor)),
    }
}

/// "İzle"ye basıldı: daha iyi görüntü hazırsa o; ölçüm sürüyorsa en çok `bekle` kadar beklenir.
pub fn birlesik(target: &Target, hash: &str, bekle: Duration) -> Option<Birlesik> {
    let k = birlesik_anahtar(target, hash);
    let h = kilit(&BIRLESIK).get(&k)?.1.clone();
    let t0 = Instant::now();
    loop {
        if let Some(b) = h.get() {
            return b.clone().filter(|b| b.zaman.elapsed() < OMUR);
        }
        if t0.elapsed() > bekle {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

// ---------------------------------------------------------------- altyazı

fn altyazi_hazirla(tb: &TorBox, target: &Target, hash: &str, b: &Baglanti) {
    let h = {
        let mut m = kilit(&ALTYAZI);
        m.retain(|_, (t, _)| t.elapsed() < OMUR);
        m.entry(anahtar(target, hash)).or_insert_with(|| (Instant::now(), Default::default())).1.clone()
    };
    h.get_or_init(|| altyazi_indir(tb, &b.url, b.filename.clone(), target, hash, None));
}

/// Hazırlanan altyazı bir kez verilir: oynarken eşitlenip dosyası değişebilir, sonraki
/// izlemede yeniden alınır. Hazırlık sürüyorsa bitmesi beklenir (oynatmayı bekletmez).
pub fn hazir_altyazi(target: &Target, hash: &str) -> Option<GecAltyazi> {
    let (_, h) = kilit(&ALTYAZI).remove(&anahtar(target, hash))?;
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(40) {
        if let Some(g) = h.get() {
            return Some(g.clone());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    None
}

// ---------------------------------------------------------------- videonun içine bakma

/// Kopyanın içindeki altyazı (sonucu kalıcı: aynı dosyaya bir kez bakılır).
fn icine_bak(tb: &TorBox, target: &Target, s: &Source) -> Option<u8> {
    static DEFTER: Lazy<Mutex<HashMap<String, u8>>> = Lazy::new(|| {
        let v = defter_yolu().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok());
        Mutex::new(v.unwrap_or_default())
    });
    let k = anahtar(target, &s.hash);
    if let Some(p) = kilit(&DEFTER).get(&k) {
        return Some(*p);
    }
    let b = baglanti_al(tb, target, s).ok()?;
    let p = crate::icizler::dosya(&b.url).map_or(0, |d| match (d.turkce, &d.cizelge) {
        (true, _) => ICINDE_TR,
        (_, Some(_)) => ICINDE_ZAMAN,
        _ => 0,
    });
    kayit(&format!("içindeki altyazı {p} · {}", b.filename));
    let mut d = kilit(&DEFTER);
    d.insert(k, p);
    if let (Some(y), Ok(s)) = (defter_yolu(), serde_json::to_string(&*d)) {
        let _ = y.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(y, s);
    }
    Some(p)
}

/// Kopyanın kendisinden zaman okunamıyorsa: aynı uzunluktaki (aynı kurgu, aynı kare hızı)
/// başka bir kopyadan. Hazır duran en çok dört kopyanın yalnız dizinine bakılır.
pub fn kardes(tb: &TorBox, target: &Target, hash: &str, sure: f64) -> Option<Arc<crate::icizler::Dosya>> {
    if sure < 60.0 {
        return None;
    }
    let l = sources::find(tb, target).0;
    let mut v: Vec<&Source> =
        l.iter().filter(|s| s.cached && !s.hash.eq_ignore_ascii_case(hash) && !s.tags.contains(&"CAM")).collect();
    let aile = |s: &Source| crate::altyazi_esle::kaynak(s.filename.as_deref().unwrap_or(&s.title));
    let bu = l.iter().find(|s| s.hash.eq_ignore_ascii_case(hash)).and_then(aile);
    v.sort_by_key(|s| (aile(s) != bu, !cok_dilli(s)));
    v.truncate(4);
    let d: Vec<_> = std::thread::scope(|sc| {
        let isler: Vec<_> =
            v.iter().map(|s| sc.spawn(|| crate::icizler::dosya(&baglanti_al(tb, target, s).ok()?.url))).collect();
        isler.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
    });
    let d = d.into_iter().filter(|d| d.cizelge.is_some() && (d.sure - sure).abs() <= 0.15).min_by(|a, b| (a.sure - sure).abs().total_cmp(&(b.sure - sure).abs()));
    kayit(&format!("kardeş kopya: {}", d.as_ref().map_or("yok".into(), |d| format!("{:.3} / {sure:.3} sn", d.sure))));
    d
}

fn defter_yolu() -> Option<std::path::PathBuf> {
    crate::config::klasorler().map(|d| d.data_dir().join("altyazi-izleri-2.json"))
}

/// Yayın platformlarının dosyalarında çoğunlukla birçok dilde altyazı bulunur.
fn cok_dilli(s: &Source) -> bool {
    let ad = s.filename.as_deref().unwrap_or(&s.title).to_uppercase();
    ad.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|x| ["NF", "DSNP", "AMZN", "HMAX", "MAX", "ATVP", "MULTI", "MULTISUB", "MSUBS", "TURKISH", "TUR", "TR"].contains(&x))
}

/// Yakın kalitedeki kopyaların altyazı uyumunu bulur ve saklar.
fn puanla(tb: &TorBox, target: &Target, list: &[Source], ok: impl Fn(&Source) -> bool + Copy, only_cached: bool) {
    let k = target_key(target);
    if kilit(&PUAN).contains_key(&k) {
        return;
    }
    let Some(b) = sources::best(list, ok, only_cached).filter(|b| b.cached) else { return };
    let adaylar = yakinlar(list, b, ok);
    let mut puan = Puanlar::new();
    // altyazısı bu yayından alınmış kopyalar (ada göre, dosyaya bakmadan)
    let altlar = crate::subs::list(target, &VideoHint::default()).unwrap_or_default();
    for s in &adaylar {
        let hint = VideoHint { filename: Some(s.filename.clone().unwrap_or_else(|| s.title.clone())), ..Default::default() };
        if altlar.iter().any(|a| a.lang == "tur" && a.uyum(&hint) >= 100) {
            puan.insert(s.hash.to_lowercase(), AYNI_YAYIN);
        }
    }
    if puan.is_empty() {
        let mut siradaki: Vec<&Source> = vec![b];
        let mut kalan: Vec<&Source> = adaylar.iter().copied().filter(|s| s.hash != b.hash).collect();
        kalan.sort_by_key(|s| !cok_dilli(s)); // sıralama kararlı: kendi içinde iyiden kötüye
        siradaki.extend(kalan);
        // ilk üçünün hiçbirinden zaman okunamıyorsa üç kopyaya daha bakılır
        for bak in siradaki.chunks(BAKILAN).take(2) {
            if !puan.is_empty() {
                break;
            }
            std::thread::scope(|sc| {
                let isler: Vec<_> = bak.iter().map(|s| (s.hash.to_lowercase(), sc.spawn(|| icine_bak(tb, target, s)))).collect();
                for (h, is) in isler {
                    if let Ok(Some(p)) = is.join() {
                        if p > 0 {
                            puan.insert(h, p);
                        }
                    }
                }
            });
        }
    }
    kilit(&PUAN).insert(k, puan);
}

// ---------------------------------------------------------------- işler

fn altyazili(target: &Target) -> bool {
    !target.turkish && !target.dublaj()
}

fn hazirla(tb: &TorBox, target: &Target, s: &Source) {
    let t0 = Instant::now();
    if let Some((kitsu, ep)) = &target.kitsu {
        let _ = crate::skip::anime(kitsu, *ep); // sunucu sonucu saklar, izlerken hemen gelir
    }
    match baglanti_al(tb, target, s) {
        Ok(b) => {
            altyazi_hazirla(tb, target, &s.hash, &b);
            kayit(&format!("hazır {} ms · {}", t0.elapsed().as_millis(), target_key(target)));
        }
        Err(e) => kayit(&format!("hazırlanamadı: {e} · {}", target_key(target))),
    }
}

/// Film sayfası açıkken her karede çağrılır; seçim değişmedikçe bir şey yapmaz.
/// `sabit`: yarım kalan film aynı kopyadan sürecek, başka kopya aranmaz.
pub fn iste(tb: TorBox, cfg: &Config, target: &Target, secili: &Source, sabit: bool, list: impl FnOnce() -> Vec<Source>, bitti: impl Fn() + Send + 'static) {
    let k = format!("{}|{}|{:?}", anahtar(target, &secili.hash), altyazili(target), istenen(target));
    {
        let mut son = kilit(&SON);
        if *son == k {
            return;
        }
        *son = k;
    }
    let nesil = NESIL.fetch_add(1, Ordering::SeqCst) + 1;
    if !secili.cached {
        return;
    }
    let (cfg, target, secili, list) = (cfg.clone(), target.clone(), secili.clone(), list());
    std::thread::spawn(move || {
        std::thread::sleep(BEKLE);
        if NESIL.load(Ordering::SeqCst) != nesil {
            return;
        }
        let mut s = secili;
        if !sabit && altyazili(&target) {
            let ok = |x: &Source| cfg.quality_ok(&x.tags);
            puanla(&tb, &target, &list, ok, cfg.only_cached);
            s = sec(&list, ok, cfg.only_cached, &target).unwrap_or(s);
            bitti();
        }
        hazirla(&tb, &target, &s);
        bitti();
        if target.dublaj() && NESIL.load(Ordering::SeqCst) == nesil {
            birlesik_hazirla(&tb, &cfg, &target, &s, &kaynaklar(&tb, &target).0);
            bitti();
        }
    });
}

/// Film sayfası kapandı: başlamamış hazırlık iptal, aynı sayfa açılırsa yeniden bakılır.
pub fn birak() {
    let mut son = kilit(&SON);
    if !son.is_empty() {
        son.clear();
        NESIL.fetch_add(1, Ordering::SeqCst);
    }
}

/// Kopya listesi: az önce bulunduysa ondan, yoksa aranır ve saklanır.
pub fn kaynaklar(tb: &TorBox, target: &Target) -> (Vec<Source>, Vec<String>) {
    let k = target_key(target);
    if let Some((z, l, w)) = kilit(&KAYNAK).get(&k) {
        if z.elapsed() < KAYNAK_OMUR && !l.is_empty() {
            return (l.clone(), w.clone());
        }
    }
    let (l, w) = sources::find(tb, target);
    if !l.is_empty() {
        let mut m = kilit(&KAYNAK);
        m.retain(|_, (z, _, _)| z.elapsed() < KAYNAK_OMUR);
        m.insert(k, (Instant::now(), l.clone(), w.clone()));
    }
    (l, w)
}

/// Bölüm listesinde kartın üstünde durulan bölüm: kopyası bulunur, bağlantısı ve
/// altyazısı alınır, tıklanınca beklemeden açılır. Aynı bölüme bir kez bakılır.
pub fn bolum(tb: TorBox, cfg: &Config, target: &Target) {
    static BAKILDI: Lazy<Mutex<HashMap<String, Instant>>> = Lazy::new(Default::default);
    let k = format!("{}|{:?}", target_key(target), target.ses_dili);
    {
        let mut m = kilit(&BAKILDI);
        m.retain(|_, z| z.elapsed() < KAYNAK_OMUR);
        if m.contains_key(&k) {
            return;
        }
        m.insert(k, Instant::now());
    }
    let (cfg, target) = (cfg.clone(), target.clone());
    std::thread::spawn(move || sonraki(&tb, &cfg, &target));
}

/// Bölüm biterken sıradaki bölüm: kopyası bulunur, bağlantısı ve altyazısı alınır.
pub fn sonraki(tb: &TorBox, cfg: &Config, target: &Target) {
    if target.turkish {
        return; // Türk yapımında önce resmî YouTube yayını açılır
    }
    let hepsi = kaynaklar(tb, target).0;
    let l = match target.ses_dili.as_deref() {
        Some("tr") => sources::dublajli(&hepsi, cfg.only_cached),
        Some(d) => sources::orijinal_sesli(&hepsi, d),
        None => hepsi.clone(),
    };
    let ok = |x: &Source| cfg.quality_ok(&x.tags);
    if altyazili(target) {
        puanla(tb, target, &l, ok, cfg.only_cached);
    }
    let s = if altyazili(target) { sec(&l, ok, cfg.only_cached, target) } else { sources::best(&l, ok, cfg.only_cached).cloned() };
    if let Some(s) = s.filter(|s| s.cached) {
        hazirla(tb, target, &s);
        birlesik_hazirla(tb, cfg, target, &s, &hepsi);
    }
}

/// Deneme sürümünde sayfada gösterilen durum.
pub fn durum(target: &Target, hash: &str) -> String {
    let k = anahtar(target, hash);
    let b = kilit(&BAGLANTI).get(&k).map(|h| h.get().map(|r| r.is_ok()));
    let hazir = match b {
        Some(Some(true)) => "Hazır",
        Some(Some(false)) => "Önceden hazırlanamadı",
        Some(None) => "Hazırlanıyor…",
        None => "Bekliyor",
    };
    let p = kilit(&PUAN).get(&target_key(target)).map(|m| m.get(&hash.to_lowercase()).copied().unwrap_or(0));
    let alt = match p.filter(|_| altyazili(target)) {
        Some(ICINDE_TR) => " · Türkçe altyazı videonun içinde",
        Some(AYNI_YAYIN) => " · Türkçe altyazı aynı yayından",
        Some(ICINDE_ZAMAN) => " · Doğru zamanlar videonun içinde, Türkçe altyazı ona göre oturtulur",
        Some(_) => " · Altyazı internetten, sese göre oturtulur",
        None => "",
    };
    format!("{hazir}{alt}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kaynak(hash: &str, ad: &str, gb: u64) -> Source {
        let (score, tags) = sources::score_title(ad);
        Source {
            hash: hash.into(),
            title: ad.into(),
            size: Some(gb * 1_000_000_000),
            seeders: None,
            cached: true,
            origin: String::new(),
            filename: None,
            score,
            tags,
            audio_tr: None,
            sesler: vec![],
        }
    }

    #[test]
    fn altyazisi_uyan_yakin_kopya_secilir() {
        let l = vec![
            kaynak("a", "Film.2024.2160p.WEB-DL.DV.HDR.HEVC-AAA", 20),
            kaynak("b", "Film.2024.2160p.WEB-DL.HDR.HEVC-BBB", 18),
            kaynak("c", "Film.2024.1080p.WEB-DL.x264-CCC", 6),
            kaynak("d", "Film.2024.2160p.WEB-DL.HEVC-DDD", 12),
        ];
        let sec = |p: &[(&str, u8)]| {
            let p: Puanlar = p.iter().map(|(h, n)| (h.to_string(), *n)).collect();
            sec_puanla(&l, |_| true, true, &p).unwrap().hash
        };
        assert_eq!(sec(&[]), "a");
        assert_eq!(sec(&[("b", ICINDE_TR)]), "b");
        assert_eq!(sec(&[("a", ICINDE_ZAMAN), ("b", ICINDE_ZAMAN)]), "a");
        // çözünürlük ve HDR altyazı için düşürülmez
        assert_eq!(sec(&[("c", ICINDE_TR), ("d", ICINDE_TR)]), "a");
    }

    /// Gerçek hesapla: cargo test --features deneme gercek_filmler -- --ignored --nocapture
    #[test]
    #[ignore]
    fn gercek_filmler() {
        crate::config::deneme_hazirla();
        let cfg = Config::load();
        let tb = TorBox::new(cfg.effective_key());
        crate::backend::set_base(&cfg);
        let t = |ad: &str, imdb: &str, b: Option<(u32, u32)>| Target {
            title: ad.into(),
            imdb: Some(imdb.into()),
            season: b.map(|x| x.0),
            episode: b.map(|x| x.1),
            ses_dili: Some("en".into()),
            ..Default::default()
        };
        for t in [t("Dune: Part Two", "tt15239678", None), t("Inception", "tt1375666", None), t("Game of Thrones", "tt0944947", Some((1, 1))), t("Stranger Things", "tt4574334", Some((4, 1))), t("Glass Onion", "tt11564570", None), t("The Vampire Diaries", "tt1405406", Some((7, 3))), t("The Vampire Diaries", "tt1405406", Some((2, 5))), t("Dexter: Resurrection", "tt33043892", Some((1, 2))), t("Chernobyl", "tt7366338", Some((1, 2))), t("Friends", "tt0108778", Some((5, 2)))] {
            let l = sources::orijinal_sesli(&sources::find(&tb, &t).0, "en");
            let ok = |s: &Source| cfg.quality_ok(&s.tags);
            let once = sources::best(&l, ok, true).cloned().expect("kopya yok");
            let t0 = Instant::now();
            puanla(&tb, &t, &l, ok, true);
            let s = sec(&l, ok, true, &t).unwrap();
            let t1 = t0.elapsed();
            hazirla(&tb, &t, &s);
            println!("\n{} · {} kopya · seçim {} ms, toplam {} ms", t.title, l.len(), t1.as_millis(), t0.elapsed().as_millis());
            println!("  eski: {} {:?}\n  yeni: {} {:?}\n  {}", once.title, once.size.map(sources::human_size), s.title, s.size.map(sources::human_size), durum(&t, &s.hash));
            let t2 = Instant::now();
            let Some(b) = hazir_baglanti(&t, &s.hash) else {
                println!("  hazır değil: {:?}", baglanti_al(&tb, &t, &s).err());
                continue;
            };
            let g = hazir_altyazi(&t, &s.hash).expect("altyazı hazır değil");
            println!("  izle'ye basınca: {} ms · {} · {}", t2.elapsed().as_millis(), b.filename, g.note);
        }
    }

    /// Videonun içinden zaman okunabilen yapımların payı (gerçek hesapla)
    #[test]
    #[ignore]
    fn kapsam() {
        crate::config::deneme_hazirla();
        let cfg = Config::load();
        let tb = TorBox::new(cfg.effective_key());
        crate::backend::set_base(&cfg);
        for satir in std::env::var("KAPSAM").unwrap().split(';') {
            let p: Vec<&str> = satir.split('|').collect();
            let n = |i: usize| p.get(i).and_then(|x| x.parse::<u32>().ok());
            let t = Target { title: p[0].into(), imdb: Some(p[1].into()), season: n(2), episode: n(3), ses_dili: Some(p.get(4).unwrap_or(&"en").to_string()), ..Default::default() };
            let l = sources::orijinal_sesli(&sources::find(&tb, &t).0, t.ses_dili.as_deref().unwrap());
            let ok = |s: &Source| cfg.quality_ok(&s.tags);
            puanla(&tb, &t, &l, ok, true);
            let Some(s) = sec(&l, ok, true, &t) else {
                println!("{:24} kopya yok", t.title);
                continue;
            };
            let bak = |s: &Source| {
                let b = match baglanti_al(&tb, &t, s) {
                    Ok(b) => b,
                    Err(e) => return format!("bağlantı yok: {e}"),
                };
                match crate::icizler::dosya(&b.url) {
                    None => format!("MKV DEĞİL · {}", b.filename),
                    Some(d) => format!("{:.3} sn · {} · {}", d.sure, d.cizelge.as_ref().map_or("YOK".into(), |c| format!("{} {}", c.dil, c.baslar.len())), b.filename),
                }
            };
            let r = bak(&s);
            println!("{:24} {r}", t.title);
            if r.contains("YOK") || r.contains("MKV DE") {
                let mut v: Vec<&Source> = l.iter().filter(|x| x.cached && x.hash != s.hash && !x.tags.contains(&"CAM")).collect();
                v.sort_by_key(|x| (!cok_dilli(x), x.size.unwrap_or(u64::MAX)));
                for x in v.into_iter().take(4) {
                    println!("{:24}   kardeş: {}", "", bak(x));
                }
            }
        }
    }

    #[test]
    fn dublaja_daha_iyi_goruntu_secilir() {
        let dub = kaynak("d", "Film.2024.1080p.BluRay.x264.TR-EN.Dublaj-TUR", 8);
        let l = vec![
            dub.clone(),
            kaynak("k", "Film.2024.720p.WEB-DL.x264-KKK", 2),
            kaynak("v", "Film.2024.2160p.WEB-DL.DV.HEVC-VVV", 20),
            kaynak("h", "Film.2024.2160p.WEB-DL.HDR.HEVC-HHH", 18),
            kaynak("c", "Film.2024.2160p.HDCAM-CCC", 4),
        ];
        let tum = |_: &Source| true;
        // yalnız Dolby Vision olan ve sinema çekimi seçilmez; daha düşüğü hiç
        assert_eq!(goruntu_kopyasi(&l, &dub, tum).map(|s| s.hash), Some("h".into()));
        // en çok 1080p izleyen: 1080p dublajdan iyisi yok
        let en_cok_1080 = |s: &Source| !s.tags.contains(&"4K");
        assert!(goruntu_kopyasi(&l, &dub, en_cok_1080).is_none());
        // dublaj 720p'deyse 1080p görüntü
        let dub720 = kaynak("d7", "Film.2024.720p.WEB-DL.TR-Dublaj", 2);
        let l2 = vec![dub720.clone(), kaynak("f", "Film.2024.1080p.BluRay.x264-FFF", 10)];
        assert_eq!(goruntu_kopyasi(&l2, &dub720, en_cok_1080).map(|s| s.hash), Some("f".into()));
    }
}
