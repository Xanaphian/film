//! Videodaki altyazının zamanları: kopyanın kendisinden, içinde altyazı yoksa aynı uzunluktaki
//! (aynı kurgu, aynı kare hızı) kardeş bir kopyadan. Bulunan çizelge diske yazılır: aynı kurgunun
//! bütün kopyalarında geçerlidir, sonraki izleyicide hiçbir kopyaya yeniden bakılmaz.

use crate::catalog::Target;
use crate::icizler::{dosya, Cizelge};
use crate::sources::{self, Source};
use once_cell::sync::Lazy;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// İki kopyanın aynı kurgu sayılması için en büyük uzunluk farkı (sn)
const FARK: f64 = 0.15;
const BAKILAN: usize = 4;

static ADRES: Lazy<Mutex<HashMap<String, Arc<Cizelge>>>> = Lazy::new(Default::default);
/// Kardeşi bulunamayan yapımlar (her açılışta kopyalara yeniden bakılmasın)
static YOK: Lazy<Mutex<HashMap<String, Instant>>> = Lazy::new(Default::default);

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Kayit {
    sure: f64,
    cizelge: Cizelge,
}

/// Bu adres için daha önce kardeşinden bulunmuş çizelge
pub fn bilinen(url: &str) -> Option<Arc<Cizelge>> {
    ADRES.lock().ok()?.get(url).cloned()
}

fn defter(target: &Target) -> Option<PathBuf> {
    let ad = match (&target.kitsu, &target.imdb) {
        (Some((k, e)), _) => format!("k{k}-{e}"),
        (_, Some(i)) => format!("{i}-{}-{}", target.season.unwrap_or(0), target.episode.unwrap_or(0)),
        _ => return None,
    };
    let ad: String = ad.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    let kok = std::env::var("CEKIRDEK_ONBELLEK").unwrap_or_else(|_| "/var/lib/naphian-cekirdek".into());
    Some(PathBuf::from(kok).join("cizelge").join(format!("{ad}.json")))
}

fn oku(target: &Target) -> Vec<Kayit> {
    defter(target).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn yaz(target: &Target, yeni: Vec<Kayit>) {
    let Some(p) = defter(target) else { return };
    let mut l = oku(target);
    for k in yeni {
        if !l.iter().any(|x| (x.sure - k.sure).abs() < 0.01) {
            l.push(k);
        }
    }
    l.truncate(12);
    let _ = p.parent().map(std::fs::create_dir_all);
    // yarım dosya okunmasın: yana yaz, adını değiştir
    let gecici = p.with_extension(format!("{:?}.tmp", std::thread::current().id()));
    if serde_json::to_string(&l).ok().and_then(|s| std::fs::write(&gecici, s).ok()).is_some() {
        let _ = std::fs::rename(&gecici, &p);
    }
}

pub fn cizelge(url: &str, target: &Target, dosya_adi: &str) -> Option<Arc<Cizelge>> {
    if let Some(c) = bilinen(url) {
        return Some(c);
    }
    let d = dosya(url)?;
    let c = if let Some(c) = &d.cizelge {
        yaz(target, vec![Kayit { sure: d.sure, cizelge: c.clone() }]);
        c.clone()
    } else if d.sure < 60.0 {
        return None;
    } else {
        en_yakin(oku(target), d.sure).or_else(|| {
            let k = format!("{:?}|{:.1}", defter(target), d.sure);
            if YOK.lock().is_ok_and(|m| m.get(&k).is_some_and(|t| t.elapsed() < Duration::from_secs(6 * 3600))) {
                return None;
            }
            let l = kardesler(target, dosya_adi);
            let c = en_yakin(l.clone(), d.sure);
            eprintln!("kardeş kopya: {} bakıldı, {}", l.len(), if c.is_some() { "bulundu" } else { "yok" });
            if let (None, Ok(mut m)) = (&c, YOK.lock()) {
                m.insert(k, Instant::now());
            }
            yaz(target, l);
            c
        })?
    };
    let c = Arc::new(c);
    if let Ok(mut m) = ADRES.lock() {
        if m.len() > 300 {
            m.clear();
        }
        m.insert(url.to_string(), c.clone());
    }
    Some(c)
}

fn en_yakin(l: Vec<Kayit>, sure: f64) -> Option<Cizelge> {
    l.into_iter()
        .filter(|k| (k.sure - sure).abs() <= FARK)
        .min_by(|a, b| (a.sure - sure).abs().total_cmp(&(b.sure - sure).abs()))
        .map(|k| k.cizelge)
}

/// Hazır duran en çok dört kopyanın yalnız dizini okunur.
fn kardesler(target: &Target, dosya_adi: &str) -> Vec<Kayit> {
    let l = sources::find(&crate::TB, target).0;
    let ad = |s: &Source| s.filename.clone().unwrap_or_else(|| s.title.clone());
    let aile = |x: &str| crate::altyazi_esle::kaynak(x);
    let bu = aile(dosya_adi);
    let mut v: Vec<&Source> = l.iter().filter(|s| s.cached && !s.tags.contains(&"CAM") && !ad(s).eq_ignore_ascii_case(dosya_adi)).collect();
    v.sort_by_key(|s| (aile(&ad(s)) != bu, !cok_dilli(&ad(s))));
    v.truncate(BAKILAN);
    std::thread::scope(|sc| {
        let isler: Vec<_> = v.iter().map(|s| sc.spawn(|| bak(target, s))).collect();
        isler.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
    })
}

fn bak(target: &Target, s: &Source) -> Option<Kayit> {
    let id = crate::magnet_ekle(&s.magnet(), &s.hash, true).ok()?;
    let t = crate::TB.torrent(id).ok()?;
    let f = crate::dosya_sec::pick_file(&t.files, target, s.filename.as_deref())?;
    let d = dosya(&crate::TB.stream_link(id, f.id).ok()?)?;
    let c = d.cizelge.as_ref()?;
    Some(Kayit { sure: d.sure, cizelge: c.clone() })
}

/// Yayın platformlarının dosyalarında çoğunlukla birçok dilde altyazı bulunur.
fn cok_dilli(ad: &str) -> bool {
    ad.to_uppercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|x| ["NF", "DSNP", "AMZN", "HMAX", "MAX", "ATVP", "MULTI", "MULTISUB", "MSUBS", "TURKISH", "TUR", "TR"].contains(&x))
}
