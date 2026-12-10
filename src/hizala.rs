//! Altyazıyı, zamanlaması güvenilir başka bir altyazıya göre hizalar
//! (yalnızca sunucu çekirdeğinde; alass-core GPL-3.0, uygulamaya girmez).
//!
//! Başka kopyadan gelen altyazıda kayma film boyunca değişebilir (farklı intro,
//! sahne kesmesi, reklam arası) ve kare hızı farklı olabilir (23.976 ↔ 25).
//! alass konuşma aralıklarını dile bakmadan eşler; önce en uygun hız oranı
//! seçilir, sonra parça parça kaydırma bulunur.

use alass_core::{TimeDelta, TimePoint, TimeSpan};

/// Bir SRT satırı: başlangıç/bitiş (ms) ve metin.
struct Satir {
    bas: i64,
    son: i64,
    metin: String,
}

fn ms(s: &str) -> Option<i64> {
    let s = s.trim().replace('.', ",");
    let (hms, kesir) = s.split_once(',').unwrap_or((&s, "0"));
    let p: Vec<i64> = hms.split(':').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
    let [h, m, sn] = p[..] else { return None };
    let kesir: String = kesir.chars().take(3).collect();
    let k: i64 = format!("{kesir:0<3}").parse().ok()?;
    Some(((h * 60 + m) * 60 + sn) * 1000 + k)
}

fn oku(srt: &str) -> Vec<Satir> {
    let srt = srt.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::new();
    for blok in srt.trim_start_matches('\u{feff}').split("\n\n") {
        let satirlar: Vec<&str> = blok.lines().collect();
        let Some(i) = satirlar.iter().take(3).position(|l| l.contains("-->")) else { continue };
        let Some((a, b)) = satirlar[i].split_once("-->") else { continue };
        let b = b.split_whitespace().next().unwrap_or("");
        let (Some(bas), Some(son)) = (ms(a), ms(b)) else { continue };
        let metin = satirlar[i + 1..].join("\n").trim().to_string();
        if !metin.is_empty() && son > bas {
            out.push(Satir { bas, son, metin });
        }
    }
    out
}

fn yaz_zaman(t: i64) -> String {
    let t = t.max(0);
    format!("{:02}:{:02}:{:02},{:03}", t / 3_600_000, t / 60_000 % 60, t / 1000 % 60, t % 1000)
}

fn yaz(s: &[Satir]) -> String {
    let mut o = String::new();
    for (n, x) in s.iter().enumerate() {
        o.push_str(&format!("{}\n{} --> {}\n{}\n\n", n + 1, yaz_zaman(x.bas), yaz_zaman(x.son), x.metin));
    }
    o
}

fn araliklar(s: &[Satir], oran: f64) -> Vec<TimeSpan> {
    s.iter()
        .map(|x| {
            let a = (x.bas as f64 * oran) as i64;
            let b = ((x.son as f64 * oran) as i64).max(a + 1);
            TimeSpan::new(TimePoint::from(a), TimePoint::from(b))
        })
        .collect()
}

/// Referans altyazının kapsadığı sürenin, verilen altyazıyla örtüşen payı (0..1).
fn ortusme(ref_: &[TimeSpan], liste: &[TimeSpan]) -> f64 {
    let mut r: Vec<(i64, i64)> = ref_.iter().map(|s| (s.start().as_i64(), s.end().as_i64())).collect();
    r.sort();
    let toplam: i64 = r.iter().map(|(a, b)| b - a).sum();
    if toplam == 0 {
        return 0.0;
    }
    let mut ortak = 0i64;
    for s in liste {
        let (a, b) = (s.start().as_i64(), s.end().as_i64());
        let i = r.partition_point(|x| x.1 <= a);
        for &(ra, rb) in &r[i..] {
            if ra >= b {
                break;
            }
            ortak += rb.min(b) - ra.max(a);
        }
    }
    ortak as f64 / toplam as f64
}

/// Hizalama sonucu: yeni SRT ve kısa açıklama.
pub struct Sonuc {
    pub srt: String,
    pub oran: f64,
    pub once: f64,
    pub sonra: f64,
}

/// `srt` altyazısını `referans`a göre hizalar. Gerçekten iyileşmiyorsa `None`.
pub fn hizala(referans: &str, srt: &str) -> Option<Sonuc> {
    let r = oku(referans);
    let mut s = oku(srt);
    if r.len() < 40 || s.len() < 40 {
        return None;
    }
    let ref_ = araliklar(&r, 1.0);
    // 1) kare hızı: tek kaydırmayla en iyi örtüşen oran
    const ORANLAR: [f64; 7] = [1.0, 25.0 / 23.976, 23.976 / 25.0, 25.0 / 24.0, 24.0 / 25.0, 24.0 / 23.976, 23.976 / 24.0];
    let mut en = (1.0, f64::MIN);
    for o in ORANLAR {
        let (_, puan) = alass_core::align_nosplit(&ref_, &araliklar(&s, o), alass_core::overlap_scoring, alass_core::NoProgressHandler);
        if puan > en.1 {
            en = (o, puan);
        }
    }
    let oran = en.0;
    let liste = araliklar(&s, oran);
    // 2) parça parça kaydırma (ceza 7: alass'ın önerdiği değer; hız için 3)
    let (kaymalar, _) = alass_core::align(&ref_, &liste, 7.0, Some(3.0), alass_core::standard_scoring, alass_core::NoProgressHandler);
    let once = ortusme(&ref_, &araliklar(&s, 1.0));
    let yeni: Vec<TimeSpan> = liste
        .iter()
        .zip(&kaymalar)
        .map(|(sp, d): (&TimeSpan, &TimeDelta)| {
            TimeSpan::new(TimePoint::from(sp.start().as_i64() + d.as_i64()), TimePoint::from(sp.end().as_i64() + d.as_i64()))
        })
        .collect();
    let sonra = ortusme(&ref_, &yeni);
    // belirgin iyileşme yoksa (zaten oturuyorsa ya da referansla ilgisizse) dokunma
    if sonra < 0.45 || sonra < once + 0.05 {
        return None;
    }
    for (x, sp) in s.iter_mut().zip(&yeni) {
        x.bas = sp.start().as_i64();
        x.son = sp.end().as_i64();
    }
    s.sort_by_key(|x| x.bas);
    Some(Sonuc { srt: yaz(&s), oran, once, sonra })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ornek(kayma: impl Fn(i64) -> i64, oran: f64) -> String {
        // düzensiz aralıklı 300 satır (konuşma deseni)
        let mut s = Vec::new();
        let mut t = 5_000i64;
        for i in 0..300i64 {
            let uzun = 900 + (i * 7919 % 2300);
            let bas = ((t + kayma(t)) as f64 * oran) as i64;
            s.push(Satir { bas, son: bas + (uzun as f64 * oran) as i64, metin: format!("satır {i}") });
            t += uzun + 300 + (i * 104_729 % 4000);
        }
        yaz(&s)
    }

    #[test]
    fn okur_ve_yazar() {
        let x = oku("1\r\n00:00:01,500 --> 00:00:02,000\r\nMerhaba\r\n\r\n2\n00:01:00.25 --> 00:01:01,000\nİki\nsatır\n");
        assert_eq!(x.len(), 2);
        assert_eq!((x[0].bas, x[0].son), (1500, 2000));
        assert_eq!(x[1].bas, 60_250);
        assert!(yaz(&x).contains("00:01:00,250 --> 00:01:01,000\nİki\nsatır"));
    }

    #[test]
    fn sabit_ve_parcali_kaymayi_duzeltir() {
        let ref_ = ornek(|_| 0, 1.0);
        // ilk yarıda +3 sn, ikinci yarıda +8 sn (farklı kesim)
        let kayik = ornek(|t| if t < 400_000 { 3000 } else { 8000 }, 1.0);
        let s = hizala(&ref_, &kayik).expect("hizalanmalı");
        assert!(s.sonra > 0.9 && s.once < 0.5, "{} {}", s.once, s.sonra);
    }

    #[test]
    fn kare_hizi_farkini_bulur() {
        let ref_ = ornek(|_| 0, 1.0);
        let pal = ornek(|_| 1200, 23.976 / 25.0);
        let s = hizala(&ref_, &pal).expect("hizalanmalı");
        assert!((s.oran - 25.0 / 23.976).abs() < 1e-6, "{}", s.oran);
        assert!(s.sonra > 0.85, "{}", s.sonra);
    }

    #[test]
    fn zaten_oturuyorsa_dokunmaz() {
        let ref_ = ornek(|_| 0, 1.0);
        assert!(hizala(&ref_, &ref_).is_none());
    }
}
