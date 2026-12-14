//! Altyazıyı videonun içindeki altyazının zamanlarına oturtur.
//!
//! MKV dosyasının dizininde (Cues) altyazı izlerinin her satırının zamanı yazar. Dizin
//! birkaç yüz KB'dir; film indirilmeden okunur. İnternetten gelen altyazı başka bir kurguya
//! göre hazırlanmış olabilir (özetsiz başlangıç, reklam araları, farklı kare hızı): satırları
//! parça parça videodakilere kaydırılır. Ses dinlenmez, oynatma başlamadan biter.

use crate::http::CLIENT;
use regex::Regex;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

// ---------------------------------------------------------------- MKV

/// Dosyadaki altyazı izleri: (dil, metin mi, yalnız tabela/zorunlu mu)
type Iz = (String, bool, bool);

/// EBML öğesi: (kimlik, gövdenin başı, uzunluk). Uzunluk bilinmiyorsa u64::MAX.
fn oge(b: &[u8], i: usize) -> Option<(u32, usize, u64)> {
    let ilk = *b.get(i)?;
    let n = ilk.leading_zeros() as usize + 1;
    if n > 4 {
        return None;
    }
    let id = b.get(i..i + n)?.iter().fold(0u32, |a, x| a << 8 | *x as u32);
    let j = i + n;
    let ilk = *b.get(j)?;
    let m = ilk.leading_zeros() as usize + 1;
    if m > 8 {
        return None;
    }
    let maske = if m == 8 { 0 } else { 0xffu8 >> m };
    let uz = b.get(j + 1..j + m)?.iter().fold((ilk & maske) as u64, |a, x| a << 8 | *x as u64);
    let sonsuz = uz == (1u64 << (7 * m)) - 1;
    Some((id, j + m, if sonsuz { u64::MAX } else { uz }))
}

fn alt_ogeler(b: &[u8]) -> Vec<(u32, &[u8])> {
    let (mut i, mut v) = (0, vec![]);
    while let Some((id, g, uz)) = oge(b, i) {
        let Some(son) = usize::try_from(uz).ok().and_then(|u| g.checked_add(u)) else { break };
        let Some(d) = b.get(g..son) else { break };
        v.push((id, d));
        i = son;
    }
    v
}

/// Bir izin bilgisi; altyazı izi değilse `None`.
fn iz_bilgisi(iz: &[u8]) -> Option<Iz> {
    let yazi = |d: &[u8]| String::from_utf8_lossy(d).trim_end_matches('\0').to_lowercase();
        let o = alt_ogeler(iz);
        let bul = |k: u32| o.iter().find(|(id, _)| *id == k).map(|(_, d)| *d);
        if bul(0x83).and_then(|d| d.last().copied()) != Some(17) {
            return None;
        }
        // dil yazmayan iz MKV kuralına göre İngilizcedir
        let dil = bul(0x22B59D).or_else(|| bul(0x22B59C)).map(yazi).unwrap_or_else(|| "eng".into());
        let ad = bul(0x536E).map(yazi).unwrap_or_default();
        let metin = bul(0x86).map(yazi).is_some_and(|c| c.starts_with("s_text"));
        let eksik = bul(0x55AA).and_then(|d| d.last().copied()) == Some(1)
            || ["forced", "sign", "song", "zorunlu"].iter().any(|e| ad.contains(e));
        Some((dil, metin, eksik))
}

/// "tur", "tr-TR" → "tr"; "eng", "en" → "en"; diğerleri ""
pub fn dil_kodu(d: &str) -> &'static str {
    [("tr", "tur"), ("en", "eng")]
        .into_iter()
        .find(|(kod, uc)| d == *uc || d == *kod || d.starts_with(&format!("{kod}-")))
        .map_or("", |(kod, _)| kod)
}

/// Videodaki altyazının satırları (sn). Resim biçimlilerde bitiş bilinmez; satırın
/// silinmesi de ayrı kayıttır, bu yüzden yalnız başlangıçlar kullanılır.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Cizelge {
    pub baslar: Vec<f64>,
    pub dil: String,
}

const CUES: u32 = 0x1C53_BB6B;
const EN_BUYUK_DIZIN: u64 = 24 << 20;

fn sayi(b: &[u8]) -> u64 {
    b.iter().fold(0, |a, x| a << 8 | *x as u64)
}

fn parca(url: &str, bas: u64, son: u64) -> Option<Vec<u8>> {
    let r = CLIENT
        .get(url)
        .header("Range", format!("bytes={bas}-{son}"))
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .ok()?;
    if r.status().as_u16() != 206 {
        return None;
    }
    Some(r.bytes().ok()?.to_vec())
}

/// Altyazı izleri: numara → (dil, metin mi)
type Izler = HashMap<u64, (String, bool)>;

/// Dosyanın başında yazanlar
struct Bas {
    /// dizinin (Cues) yeri
    dizin: Option<u64>,
    /// bir zaman biriminin saniyesi
    olcek: f64,
    /// videonun uzunluğu (sn)
    sure: f64,
    izler: Izler,
}

fn ondalik(b: &[u8]) -> f64 {
    match b.len() {
        4 => f32::from_be_bytes(b.try_into().unwrap()) as f64,
        8 => f64::from_be_bytes(b.try_into().unwrap()),
        _ => 0.0,
    }
}

fn bas_oku(b: &[u8]) -> Option<Bas> {
    let (id, g, uz) = oge(b, 0)?;
    if id != 0x1A45_DFA3 {
        return None;
    }
    let (id, seg, _) = oge(b, g.checked_add(uz as usize)?)?;
    if id != 0x1853_8067 {
        return None;
    }
    let (mut i, mut yer, mut olcek, mut sure, mut izler) = (seg, None, 1_000_000u64, 0.0, HashMap::new());
    while let Some((id, g, uz)) = oge(b, i) {
        if id == CUES {
            yer = Some(i as u64);
        }
        if id == 0x1F43_B675 {
            break;
        }
        let Some(son) = usize::try_from(uz).ok().and_then(|u| g.checked_add(u)) else { break };
        let Some(d) = b.get(g..son) else { break };
        match id {
            0x114D_9B74 => {
                for (_, s) in alt_ogeler(d) {
                    let o = alt_ogeler(s);
                    let bul = |k: u32| o.iter().find(|(id, _)| *id == k).map(|(_, d)| sayi(d));
                    if bul(0x53AB) == Some(CUES as u64) {
                        yer = bul(0x53AC).map(|p| seg as u64 + p);
                    }
                }
            }
            0x1549_A966 => {
                for (id, d) in alt_ogeler(d) {
                    match id {
                        0x2A_D7B1 => olcek = sayi(d),
                        0x4489 => sure = ondalik(d),
                        _ => {}
                    }
                }
            }
            0x1654_AE6B => {
                for (_, iz) in alt_ogeler(d).into_iter().filter(|(id, _)| *id == 0xAE) {
                    let no = alt_ogeler(iz).into_iter().find(|(id, _)| *id == 0xD7).map(|(_, d)| sayi(d));
                    if let (Some(no), Some((dil, metin, false))) = (no, iz_bilgisi(iz)) {
                        izler.insert(no, (dil, metin));
                    }
                }
            }
            _ => {}
        }
        i = son;
    }
    let olcek = olcek as f64 / 1e9;
    Some(Bas { dizin: yer, olcek, sure: sure * olcek, izler })
}

/// Bütün konuşmaları taşıyor mu: dakikada üç satırdan az olan iz yalnız tabela ve yabancı repliktir.
fn dolu(baslar: &[f64]) -> bool {
    baslar.len() >= 60 && baslar.len() as f64 >= 3.0 * (baslar[baslar.len() - 1] - baslar[0]) / 60.0
}

fn dizin_oku(b: &[u8], olcek: f64, izler: &Izler) -> Option<Cizelge> {
    let mut v: HashMap<u64, Vec<f64>> = HashMap::new();
    for (_, p) in alt_ogeler(b).into_iter().filter(|(id, _)| *id == 0xBB) {
        let o = alt_ogeler(p);
        let Some(t) = o.iter().find(|(id, _)| *id == 0xB3).map(|(_, d)| sayi(d) as f64 * olcek) else { continue };
        for (_, k) in o.iter().filter(|(id, _)| *id == 0xB7) {
            if let Some(no) = alt_ogeler(k).into_iter().find(|(id, _)| *id == 0xF7).map(|(_, d)| sayi(d)) {
                if izler.contains_key(&no) {
                    v.entry(no).or_default().push(t);
                }
            }
        }
    }
    let sira = |no: u64| {
        let (dil, metin) = &izler[&no];
        (!metin, match dil_kodu(dil) { "tr" => 0, "en" => 1, _ => 2 }, no)
    };
    let (no, mut baslar) = v
        .into_iter()
        .filter(|(_, l)| dolu(l))
        .min_by_key(|(no, _)| sira(*no))?;
    baslar.sort_by(f64::total_cmp);
    baslar.dedup_by(|a, b| (*a - *b).abs() < 0.05);
    Some(Cizelge { baslar, dil: izler[&no].0.clone() })
}

/// Videonun uzunluğu ve içindeki altyazının zamanları
pub struct Dosya {
    pub sure: f64,
    /// içinde tam Türkçe altyazı var
    pub turkce: bool,
    pub cizelge: Option<Cizelge>,
}

type Defter = Mutex<HashMap<String, Arc<OnceLock<Option<Arc<Dosya>>>>>>;

/// MKV değilse ya da okunamazsa `None`.
/// Aynı adres bir kez okunur (kopya seçilirken okunan, altyazı oturtulurken de kullanılır).
pub fn dosya(url: &str) -> Option<Arc<Dosya>> {
    static OKUNAN: once_cell::sync::Lazy<Defter> = once_cell::sync::Lazy::new(Default::default);
    let h = {
        let mut m = OKUNAN.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() > 60 {
            m.clear();
        }
        m.entry(url.to_string()).or_default().clone()
    };
    h.get_or_init(|| {
        let b = bas_oku(&parca(url, 0, (1 << 20) - 1)?)?;
        let turkce = b.izler.values().any(|(d, _)| dil_kodu(d) == "tr");
        Some(Arc::new(Dosya { sure: b.sure, turkce, cizelge: cizelge_al(url, &b) }))
    })
    .clone()
}

fn cizelge_al(url: &str, b: &Bas) -> Option<Cizelge> {
    let (yer, olcek, izler) = (b.dizin?, b.olcek, &b.izler);
    (!izler.is_empty()).then_some(())?;
    let ilk = parca(url, yer, yer + (2 << 20) - 1)?;
    let (id, g, uz) = oge(&ilk, 0)?;
    if id != CUES || uz > EN_BUYUK_DIZIN {
        return None;
    }
    let son = g + uz as usize;
    let tam = if ilk.len() < son { [ilk.clone(), parca(url, yer + ilk.len() as u64, yer + son as u64 - 1)?].concat() } else { ilk };
    dizin_oku(tam.get(g..son)?, olcek, izler)
}

// ---------------------------------------------------------------- oturtma

#[cfg(not(feature = "sunucu"))]
use crate::hazirlik::kayit;
#[cfg(feature = "sunucu")]
fn kayit(_: &str) {}

/// Zamanları doğru bilinen bir altyazıdan çizelge (sunucuda: videoyla aynı yayının altyazısı)
#[cfg_attr(not(feature = "sunucu"), allow(dead_code))]
pub fn srt_cizelgesi(srt: &str) -> Cizelge {
    let mut baslar: Vec<f64> = crate::subs::parse_srt(srt).iter().map(|c| c.start).collect();
    baslar.sort_by(f64::total_cmp);
    baslar.dedup_by(|a, b| (*a - *b).abs() < 0.05);
    Cizelge { baslar, dil: String::new() }
}

/// Kayma ızgarası (sn) ve aranan en büyük kayma
const K: f64 = 0.1;
const ARALIK: f64 = 180.0;
/// Yeni bir kaymaya geçmenin bedeli (eşleşen satır sayısı olarak)
const CEZA: f32 = 5.0;

/// Oturan altyazının niteliği (büyük olan iyi)
#[derive(Clone, Copy)]
pub struct Uyum {
    /// videodaki bir satırla aynı anda başlayan satırların payı
    pub tutan: f64,
    /// videoda konuşulup altyazının başında bulunmayan satırlar ("Daha önce…" özeti gibi)
    pub bas_eksik: usize,
}

pub enum Oturma {
    /// Zamanları videoyla zaten aynı
    Dogru(Uyum),
    Duzeldi {
        srt: String,
        #[cfg_attr(not(test), allow(dead_code))]
        en_cok: f64,
        uyum: Uyum,
    },
    /// Başka bölümün ya da yapımın altyazısı
    Uymuyor,
}

fn en_yakin(r: &[f64], t: f64) -> f64 {
    let i = r.partition_point(|x| *x < t);
    [i.checked_sub(1), Some(i)]
        .into_iter()
        .flatten()
        .filter_map(|i| r.get(i))
        .map(|x| x - t)
        .min_by(|a, b| a.abs().total_cmp(&b.abs()))
        .unwrap_or(f64::MAX)
}

/// Her satırın kayması (Viterbi): videodaki bir satırla aynı anda başlaması puan,
/// kaymanın değişmesi bedel.
fn yol(bas: &[f64], r: &[f64]) -> (f32, Vec<f64>) {
    let n = (2.0 * ARALIK / K) as usize + 1;
    let uzun = ((bas[bas.len() - 1] + 2.0 * ARALIK) / K) as usize + 2;
    // izgara[i]: i*K - ARALIK anında başlayan satırın puanı
    let izgara: Vec<f32> =
        (0..uzun).map(|i| (1.0 - en_yakin(r, i as f64 * K - ARALIK).abs() / 0.35).max(0.0) as f32).collect();
    let mut p = vec![0f32; n];
    let mut nereden: Vec<Vec<u16>> = Vec::with_capacity(bas.len());
    for b in bas {
        let (m, en) = p.iter().copied().enumerate().fold((0, f32::MIN), |x, (i, v)| if v > x.1 { (i, v) } else { x });
        let ilk = (b / K).round() as usize;
        let mut g = vec![0u16; n];
        for (s, v) in p.iter_mut().enumerate() {
            let (k, eski) = if *v >= en - CEZA { (s, *v) } else { (m, en - CEZA) };
            g[s] = k as u16;
            *v = eski + izgara.get(ilk + s).copied().unwrap_or(0.0);
        }
        nereden.push(g);
    }
    let (mut s, puan) = p.iter().copied().enumerate().fold((0, f32::MIN), |x, (i, v)| if v > x.1 { (i, v) } else { x });
    let mut kay = vec![0.0; bas.len()];
    for i in (0..bas.len()).rev() {
        kay[i] = s as f64 * K - ARALIK;
        s = nereden[i][s] as usize;
    }
    (puan, kay)
}

fn ortanca(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn zaman_oku(s: &str) -> f64 {
    let p: Vec<f64> = s.replace(',', ".").split(':').filter_map(|x| x.parse().ok()).collect();
    p.iter().fold(0.0, |a, x| a * 60.0 + x)
}

fn zaman_yaz(t: f64) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// `srt`yi videodaki zamanlara oturtur.
pub fn oturt(c: &Cizelge, srt: &str) -> Oturma {
    static Z: once_cell::sync::Lazy<Regex> = once_cell::sync::Lazy::new(|| {
        Regex::new(r"(?m)^\s*(\d{1,2}:\d{2}:\d{2}[,.]\d{1,3})\s*-->\s*(\d{1,2}:\d{2}:\d{2}[,.]\d{1,3})").unwrap()
    });
    let metin = srt.replace("\r\n", "\n").replace('\r', "\n");
    // (zaman, blok) çiftleri: satırlar yeni sırayla yazılır
    let mut l: Vec<(f64, f64, String)> = metin
        .split("\n\n")
        .filter_map(|b| {
            let m = Z.captures(b)?;
            let yazi = b[m.get(0)?.end()..].split_once('\n').map(|x| x.1).unwrap_or("").trim_end();
            let (x, y) = (zaman_oku(&m[1]), zaman_oku(&m[2]));
            (!yazi.trim().is_empty() && y > x && x < 36_000.0).then(|| (x, y, yazi.to_string()))
        })
        .collect();
    l.sort_by(|a, b| a.0.total_cmp(&b.0));
    // yarım dosya ya da seyrek ölçü (yalnız tabela ve yabancı replikler)
    if l.len() < 40 || !dolu(&c.baslar) {
        return Oturma::Uymuyor;
    }
    // hız farkı (23,976 ↔ 25 gibi) ancak belirgin daha iyiyse kabul edilir
    const HIZ: [f64; 7] =
        [1.0, 25.0 / 23.976, 23.976 / 25.0, 25.0 / 24.0, 24.0 / 25.0, 24.0 / 23.976, 23.976 / 24.0];
    let mut en: Option<(f32, f64, Vec<f64>)> = None;
    for o in HIZ {
        let bas: Vec<f64> = l.iter().map(|x| x.0 * o).collect();
        let (p, kay) = yol(&bas, &c.baslar);
        if en.as_ref().is_none_or(|e| p > e.0 * 1.08) {
            en = Some((p, o, kay));
        }
    }
    let (_, oran, mut kay) = en.unwrap();
    // her parçada ince ayar: eşleşen satırların ortanca farkı
    let mut i = 0;
    while i < l.len() {
        let mut j = i + 1;
        while j < l.len() && (kay[j] - kay[i]).abs() < K / 2.0 {
            j += 1;
        }
        let mut f: Vec<f64> = (i..j).map(|k| en_yakin(&c.baslar, l[k].0 * oran + kay[k])).filter(|d| d.abs() < 0.35).collect();
        if !f.is_empty() {
            let d = ortanca(&mut f);
            kay[i..j].iter_mut().for_each(|k| *k += d);
        }
        i = j;
    }
    // videodaki satırların yoğunluğuna göre rastlantıyla tutacak paydan belirgin fazla olmalı
    let tuttu = l.iter().zip(&kay).filter(|(x, k)| en_yakin(&c.baslar, x.0 * oran + **k).abs() <= 0.2).count() as f64 / l.len() as f64;
    // yanlış altyazı ancak sık sık, büyük sıçramalarla "tutturulur"
    let oynama: f64 = kay.windows(2).map(|w| (w[0] - w[1]).abs()).sum();
    let sure = (c.baslar[c.baslar.len() - 1] - c.baslar[0]).max(1.0);
    let sans = (0.4 * c.baslar.len() as f64 / sure).min(1.0);
    kayit(&format!("  oturtma: tutan %{:.0}, rastlantı %{:.0}, hız {oran:.4}, baş {:+.2}, son {:+.2}, toplam sıçrama {oynama:.0} sn", tuttu * 100.0, sans * 100.0, kay[0], kay[kay.len() - 1]));
    if tuttu < sans + if oynama <= EN_COK_OYNAMA { 0.2 } else { 0.4 } {
        return Oturma::Uymuyor;
    }
    let ilk = l.iter().zip(&kay).map(|(x, k)| x.0 * oran + k).find(|t| en_yakin(&c.baslar, *t).abs() <= 0.35).unwrap_or(0.0);
    let uyum = Uyum { tutan: tuttu, bas_eksik: c.baslar.iter().filter(|t| **t < ilk - 0.5).count() };
    let en_cok = l.iter().zip(&kay).map(|(x, k)| (x.0 * oran + k - x.0).abs()).fold(0.0, f64::max);
    kayit(&format!("  en büyük düzeltme {en_cok:.2} sn"));
    if en_cok < 0.25 {
        return Oturma::Dogru(uyum);
    }
    let mut yeni: Vec<(f64, f64, &str)> =
        l.iter().zip(&kay).map(|(x, k)| (x.0 * oran + k, x.1 * oran + k, x.2.as_str())).filter(|x| x.1 > 0.0).collect();
    yeni.sort_by(|a, b| a.0.total_cmp(&b.0));
    let srt = yeni.iter().enumerate().map(|(i, (a, b, y))| format!("{}\n{} --> {}\n{y}\n\n", i + 1, zaman_yaz(*a), zaman_yaz(*b))).collect();
    Oturma::Duzeldi { srt, en_cok, uyum }
}

/// Başka kurgudaki altyazının bölüm boyunca toplam sıçraması (sn) bunu geçmez
const EN_COK_OYNAMA: f64 = 40.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// Düzensiz aralıklı satırlar (konuşma gibi)
    fn satirlar(n: usize, tohum: u64) -> Vec<f64> {
        let (mut t, mut x) = (2.0, tohum);
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                t += 1.2 + (x >> 40) as f64 % 500.0 / 100.0;
                t
            })
            .collect()
    }

    fn srt(b: &[f64]) -> String {
        b.iter().enumerate().map(|(i, t)| format!("{}\n{} --> {}\nsatır {i}\n\n", i + 1, zaman_yaz(*t), zaman_yaz(t + 1.0))).collect()
    }

    fn basla(s: &str) -> Vec<f64> {
        crate::subs::parse_srt(s).iter().map(|c| c.start).collect()
    }

    #[test]
    fn ozetsiz_ve_reklam_arali_altyazi_oturur() {
        let v = satirlar(500, 7);
        let c = Cizelge { baslar: v.clone(), dil: "eng".into() };
        assert!(matches!(oturt(&c, &srt(&v)), Oturma::Dogru(_)));
        // ilk 15 satır (özet) yok; 50 sn erken, her 100 satırda 2 sn daha; üç satırdan biri birleşik
        let e: Vec<f64> = v.iter().enumerate().skip(15).filter(|(i, _)| i % 3 != 0).map(|(i, t)| t - 50.0 - (i / 100) as f64 * 2.0).filter(|t| *t > 0.0).collect();
        let Oturma::Duzeldi { srt: s, en_cok, .. } = oturt(&c, &srt(&e)) else { panic!() };
        assert!((en_cok - 58.0).abs() < 0.3, "{en_cok}");
        let b = basla(&s);
        let iyi = b.iter().filter(|t| en_yakin(&v, **t).abs() < 0.05).count();
        assert!(iyi * 100 >= b.len() * 97, "{iyi}/{}", b.len());
        // kare hızı farkı
        let h: Vec<f64> = v.iter().map(|t| t * 23.976 / 25.0 + 3.0).collect();
        let Oturma::Duzeldi { srt: s, .. } = oturt(&c, &srt(&h)) else { panic!() };
        let b = basla(&s);
        assert!(b.iter().zip(&v).filter(|(a, b)| (*a - *b).abs() < 0.15).count() * 100 >= b.len() * 95);
        // seyrek ölçü (yalnız yabancı replikler) altyazıyı bozmamalı
        let seyrek = Cizelge { baslar: v.iter().copied().step_by(8).collect(), dil: String::new() };
        assert!(matches!(oturt(&seyrek, &srt(&e)), Oturma::Uymuyor));
        // başka bölüm
        assert!(matches!(oturt(&c, &srt(&satirlar(500, 99))), Oturma::Uymuyor));
    }

    fn e(id: &[u8], govde: &[u8]) -> Vec<u8> {
        let mut v = id.to_vec();
        v.extend([0x40 | (govde.len() >> 8) as u8, govde.len() as u8]);
        v.extend(govde);
        v
    }

    #[test]
    fn mkv_dizini() {
        let iz = |no: u8, tur: u8, kodek: &str, dil: Option<&str>, ad: &str| {
            let mut g = [e(&[0xD7], &[no]), e(&[0x83], &[tur]), e(&[0x86], kodek.as_bytes())].concat();
            if let Some(d) = dil {
                g.extend(e(&[0x22, 0xB5, 0x9C], d.as_bytes()));
            }
            g.extend(e(&[0x53, 0x6E], ad.as_bytes()));
            e(&[0xAE], &g)
        };
        let dosya = |izler: Vec<Vec<u8>>| {
            let mut v = e(&[0x1A, 0x45, 0xDF, 0xA3], &[0; 10]);
            v.extend([0x18, 0x53, 0x80, 0x67, 0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
            let yer = [e(&[0x53, 0xAB], &[0x1C, 0x53, 0xBB, 0x6B]), e(&[0x53, 0xAC], &[0x10, 0x00])].concat();
            v.extend(e(&[0x11, 0x4D, 0x9B, 0x74], &e(&[0x4D, 0xBB], &yer)));
            v.extend(e(&[0x15, 0x49, 0xA9, 0x66], &e(&[0x44, 0x89], &1_334_368f64.to_be_bytes())));
            v.extend(e(&[0x16, 0x54, 0xAE, 0x6B], &izler.concat()));
            v
        };
        let b = bas_oku(&dosya(vec![
            iz(1, 2, "A_EAC3", Some("tur"), ""),
            iz(2, 17, "S_TEXT/UTF8", Some("tur"), "Forced"),
            iz(3, 17, "S_TEXT/UTF8", None, ""),
            iz(4, 17, "S_HDMV/PGS", Some("tr-TR"), ""),
        ]))
        .unwrap();
        // baş bölümü 10+5, gövdenin başı 12 bayt sonra
        assert_eq!(b.dizin, Some(16 + 12 + 0x1000));
        assert!((b.sure - 1334.368).abs() < 1e-6);
        assert_eq!(b.izler.len(), 2);
        assert_eq!(b.izler[&3], ("eng".into(), true));
        assert_eq!(b.izler[&4], ("tr-tr".into(), false));
        assert!(bas_oku(b"\0\0\0 ftypmp42").is_none());
        // dizin: iki izin satırları; metin olan seçilir
        let d: Vec<u8> = (0..80u16)
            .flat_map(|i| {
                let t = e(&[0xB3], &(i * 700).to_be_bytes());
                e(&[0xBB], &[t, e(&[0xB7], &e(&[0xF7], &[3])), e(&[0xB7], &e(&[0xF7], &[4]))].concat())
            })
            .collect();
        let c = dizin_oku(&d, 0.001, &b.izler).unwrap();
        assert_eq!((c.baslar.len(), c.dil.as_str()), (80, "eng"));
        assert!((c.baslar[2] - 1.4).abs() < 1e-9);
    }

    /// Elle: OTURT_URL (dosyada adres) ve OTURT_SRT (; ile ayrılmış dosyalar)
    #[test]
    #[ignore]
    fn gercek_dosya() {
        if let Ok(r) = std::env::var("OTURT_OLCU") {
            let c = srt_cizelgesi(&std::fs::read_to_string(r).unwrap());
            for p in std::env::var("OTURT_SRT").unwrap().split(';') {
                match oturt(&c, &std::fs::read_to_string(p).unwrap()) {
                    Oturma::Dogru(_) => println!("{p}: doğru"),
                    Oturma::Uymuyor => println!("{p}: dokunulmadı"),
                    Oturma::Duzeldi { en_cok, .. } => println!("{p}: düzeldi {en_cok:.2}"),
                }
            }
            return;
        }
        let url = std::fs::read_to_string(std::env::var("OTURT_URL").unwrap()).unwrap();
        let t = std::time::Instant::now();
        let c = dosya(url.trim()).expect("okunamadı");
        let c = c.cizelge.as_ref().expect("dizin yok");
        println!("{} {} satır, {} ms", c.dil, c.baslar.len(), t.elapsed().as_millis());
        for p in std::env::var("OTURT_SRT").unwrap().split(';') {
            let t = std::time::Instant::now();
            let s = std::fs::read_to_string(p).unwrap();
            let r = match oturt(c, &s) {
                Oturma::Dogru(_) => "doğru".into(),
                Oturma::Uymuyor => "UYMUYOR".into(),
                Oturma::Duzeldi { srt, en_cok, .. } => {
                    let y = crate::subs::parse_srt(&srt);
                    let x = y.iter().find(|c| c.text.contains("Tyler")).map(|c| c.start);
                    format!("düzeldi {en_cok:.2}; ilk Tyler {x:?}; satır {}", y.len())
                }
            };
            println!("{:?} {r} ({} ms)", std::path::Path::new(p).file_name().unwrap(), t.elapsed().as_millis());
        }
    }
}
