//! Oynarken çözünürlük seçimi (4K / 1080P / 720P / 480P).
//!
//! Küçük görüntüyü sunucu hazırlar (`/api/goruntu`): dublaj yalnız 4K kopyada olsa da ses oradan
//! alınır. Yayının zaman çizgisi asıl dosyanınkiyle aynıdır; hazırlanırken film sürer, hazır olunca
//! oynatıcı aynı dakikadan öteki adrese geçer. Altyazılar yeniden eklenir, geçmişe yazılan dakika
//! ve kopya değişmez.

use crate::catalog::Target;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Oynatılan kopyanın ne olduğu: sunucu filmin küçük kopyasını bununla arar
#[derive(Clone)]
pub struct Kopya {
    pub hash: String,
    pub target: Target,
}

/// Son seçilen çözünürlük: dizinin sonraki bölümü de onunla açılır
static SON: Mutex<(String, u32)> = Mutex::new((String::new(), 0));

/// Seçili altyazı (dosya değişince yeniden eklenecek harici izlerle birlikte)
#[derive(Default)]
struct Altyazilar {
    /// dosya, ad, dil, seçili mi
    harici: Vec<(String, String, String, bool)>,
    gomulu: Option<i64>,
}

struct Gecis {
    adres: String,
    boy: u32,
    konum: f64,
    alt: Altyazilar,
    el_kayma: bool,
    basladi: Instant,
}

struct Is {
    boy: u32,
    gelen: Receiver<Result<String, String>>,
    dur: Arc<AtomicBool>,
}

pub struct Goruntu {
    url: String,
    kopya: Kopya,
    cihaz: String,
    asil: u32,
    /// 0: dosyanın kendisi oynuyor
    simdi: u32,
    ses: Option<i64>,
    /// Dosyanın içindeki altyazı küçük yayında yoktur; asıl dosyaya dönünce yeniden açılır
    gomulu: Option<i64>,
    /// Onun yerine kendiliğinden açılan indirilmiş altyazı
    yerine: Option<String>,
    is: Option<Is>,
    gecis: Option<Gecis>,
    esik: Option<(f64, Instant)>,
}

/// Görüntünün eninden çözünürlük adı (sinema oranında 1080p'nin boyu 800 kadardır)
fn boyu(en: f64) -> u32 {
    match en as u32 {
        2001.. => 2160,
        1301..=2000 => 1080,
        901..=1300 => 720,
        _ => 480,
    }
}

pub fn adi(boy: u32) -> String {
    if boy == 2160 { "4K".into() } else { format!("{boy}P") }
}

fn yazi(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn altyazilar(ipc: &str) -> Altyazilar {
    let mut a = Altyazilar::default();
    let l = crate::player::query_values(ipc, &["track-list"]).and_then(|mut v| v.remove(0));
    for t in l.as_ref().and_then(Value::as_array).into_iter().flatten().filter(|t| yazi(t, "type") == "sub") {
        let secili = t.get("selected").and_then(Value::as_bool) == Some(true);
        match t.get("external-filename").and_then(Value::as_str) {
            Some(f) => a.harici.push((f.to_string(), yazi(t, "title"), yazi(t, "lang"), secili)),
            None if secili => a.gomulu = t.get("id").and_then(Value::as_i64),
            None => {}
        }
    }
    a
}

impl Goruntu {
    pub fn yeni(url: &str, kopya: Kopya) -> Self {
        let an = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        Self {
            url: url.to_string(),
            kopya,
            cihaz: format!("m{}-{an}", std::process::id()),
            asil: 0,
            simdi: 0,
            ses: None,
            gomulu: None,
            yerine: None,
            is: None,
            gecis: None,
            esik: None,
        }
    }

    /// Okunan dakika yazılabilir mi? Adres değişirken oynatıcı kısa süre baştaymış gibi görünür.
    pub fn konum_gecerli(&mut self, p: f64) -> bool {
        if self.gecis.is_some() {
            return false;
        }
        if let Some((k, an)) = self.esik {
            if p < k - 30.0 && an.elapsed() < Duration::from_secs(20) {
                return false;
            }
            self.esik = None;
        }
        true
    }

    fn bildir(&self, ipc: &str) {
        let d = json!({ "asil": self.asil, "simdi": if self.simdi == 0 { self.asil } else { self.simdi },
            "bekle": self.is.as_ref().map(|i| i.boy).or(self.gecis.as_ref().map(|g| g.boy)).unwrap_or(0) });
        crate::player::command(ipc, json!(["set_property", "user-data/torbank/boy", d.to_string()]));
    }

    fn soyle(ipc: &str, m: &str) {
        crate::player::command(ipc, json!(["show-text", m, 5000]));
    }

    /// Oynatma döngüsünün her adımında çağrılır.
    pub fn adim(&mut self, ipc: &str, pos: Option<f64>, dur: Option<f64>) {
        let Some(v) = crate::player::query_values(ipc, &["user-data/torbank/boy_sec", "path", "duration", "width", "idle-active"]) else { return };
        let sayi = |i: usize| v[i].as_ref().and_then(Value::as_f64);
        let yol = v[1].as_ref().and_then(Value::as_str).unwrap_or_default().to_string();
        let acik = sayi(2).is_some();
        let bosta = v[4].as_ref().and_then(Value::as_bool) == Some(true);

        if self.asil == 0 {
            // dosya açıldı: çözünürlüğü belli
            let Some(en) = sayi(3).filter(|e| *e > 0.0 && acik) else { return };
            self.asil = boyu(en);
            self.bildir(ipc);
            let son = SON.lock().map(|s| s.clone()).unwrap_or_default();
            if self.kopya.target.episode.is_some() && son.0 == self.kopya.target.title && son.1 > 0 && son.1 < self.asil {
                self.iste(ipc, son.1, pos);
            }
        }

        if let Some(g) = self.gecis.take_if(|g| acik && g.adres == yol) {
            self.gecildi(ipc, g);
        } else if self.gecis.as_ref().is_some_and(|g| g.basladi.elapsed() > Duration::from_secs(90)) && self.gecis.as_ref().is_some_and(|g| g.adres != self.url) {
            self.asila_don(ipc, pos, "Küçük görüntü açılamadı");
        } else if bosta && (self.simdi != 0 || self.gecis.is_some()) {
            // küçük yayın bitti ya da koptu (oynatıcı bu sırada kendiliğinden kapanmaz)
            match (pos, dur) {
                (Some(p), Some(d)) if self.gecis.is_none() && p > d - 20.0 => {
                    crate::player::command(ipc, json!(["quit"]));
                }
                _ if self.gecis.as_ref().is_some_and(|g| g.adres == self.url) => {
                    // asıl dosya da açılmadı
                    if self.gecis.as_ref().is_some_and(|g| g.basladi.elapsed() > Duration::from_secs(3)) {
                        crate::player::command(ipc, json!(["quit"]));
                    }
                }
                _ if self.gecis.as_ref().is_some_and(|g| g.basladi.elapsed() < Duration::from_secs(1)) => {}
                _ => self.asila_don(ipc, pos, "Küçük görüntü koptu, filmin kendisi açılıyor"),
            }
        }

        if let Some(b) = sayi(0).filter(|b| *b > 0.5).map(|b| b as u32) {
            crate::player::command(ipc, json!(["set_property", "user-data/torbank/boy_sec", 0]));
            if let Ok(mut s) = SON.lock() {
                *s = (self.kopya.target.title.clone(), if b >= self.asil { 0 } else { b });
            }
            let bekleyen = self.birak();
            let simdi = if self.simdi == 0 { self.asil } else { self.simdi };
            if b >= self.asil {
                if self.simdi != 0 {
                    self.asila_don(ipc, pos, "");
                } else if bekleyen {
                    self.kapat_iste();
                }
            } else if b != simdi || bekleyen {
                self.iste(ipc, b, pos);
            }
            self.bildir(ipc);
        }

        let sonuc = match self.is.as_ref().map(|i| i.gelen.try_recv()) {
            Some(Ok(r)) => r,
            Some(Err(TryRecvError::Disconnected)) => Err("Hazırlanamadı".into()),
            _ => return,
        };
        let Some(is) = self.is.take() else { return };
        match sonuc {
            Ok(adres) => self.gec(ipc, crate::backend::abs_url(&adres), is.boy, pos),
            Err(e) => Self::soyle(ipc, &e),
        }
        self.bildir(ipc);
    }

    /// Bekleyen isteği yarıda bırakır. Dönen: bekleyen var mıydı
    fn birak(&mut self) -> bool {
        self.is.take().map(|i| i.dur.store(true, Ordering::Relaxed)).is_some()
    }

    fn kapat_iste(&self) {
        let c = self.cihaz.clone();
        std::thread::spawn(move || {
            let _ = crate::backend::goruntu_kapat(&c);
        });
    }

    /// Oynatma bitti
    pub fn kapat(&mut self) {
        if self.birak() || self.simdi != 0 || self.gecis.is_some() {
            self.kapat_iste();
        }
    }

    fn iste(&mut self, ipc: &str, boy: u32, pos: Option<f64>) {
        if self.simdi == 0 {
            self.ses = crate::player::query(ipc, &["current-tracks/audio/id"]).and_then(|v| v[0]).map(|x| x as i64);
        }
        Self::soyle(ipc, &format!("{} hazırlanıyor, film sürüyor…", adi(boy)));
        let (gonder, gelen) = channel();
        let dur = Arc::new(AtomicBool::new(false));
        let govde = json!({ "url": self.url, "hash": self.kopya.hash, "target": self.kopya.target, "boy": boy,
            "ses_no": self.ses.map(|i| (i - 1).max(0)), "bas": pos.unwrap_or(0.0).max(0.0), "cihaz": self.cihaz });
        let d = dur.clone();
        std::thread::spawn(move || {
            let _ = gonder.send(crate::backend::goruntu(govde, &d));
        });
        self.is = Some(Is { boy, gelen, dur });
        self.bildir(ipc);
    }

    fn asila_don(&mut self, ipc: &str, pos: Option<f64>, not: &str) {
        self.birak();
        self.kapat_iste();
        if !not.is_empty() {
            Self::soyle(ipc, not);
        }
        let konum = self.gecis.as_ref().map(|g| g.konum).or(pos);
        self.gec(ipc, self.url.clone(), 0, konum);
        self.bildir(ipc);
    }

    /// Oynatıcıyı aynı dakikadan öteki adrese geçirir.
    fn gec(&mut self, ipc: &str, adres: String, boy: u32, pos: Option<f64>) {
        let cmd = |v: Value| crate::player::command(ipc, v);
        let simdi = crate::player::query(ipc, &["time-pos", "user-data/torbank/el_kayma"]).unwrap_or_else(|| vec![None, None]);
        let konum = simdi[0].filter(|_| self.gecis.is_none()).or(pos).unwrap_or(0.0).max(0.0);
        let el_kayma = self.gecis.as_ref().map_or(simdi[1].unwrap_or(0.0) > 0.5, |g| g.el_kayma);
        // önceki geçiş bitmediyse altyazılar daha eklenmedi: onun listesi geçerli
        let gecilmisti = self.gecis.is_none();
        let alt = self.gecis.take().map(|g| g.alt).unwrap_or_else(|| altyazilar(ipc));
        if self.simdi == 0 && boy != 0 {
            (self.gomulu, self.yerine) = (alt.gomulu, None);
        } else if gecilmisti && self.yerine.is_some() && alt.harici.iter().find(|a| a.3).map(|a| &a.0) != self.yerine.as_ref() {
            self.gomulu = None;     // kullanıcı bu arada başka altyazı açtı ya da kapattı
        }
        // küçük yayın koparsa oynatıcı kapanmasın; asıl dosya açılınca eski hâline döner
        cmd(json!(["set_property", "idle", "yes"]));
        cmd(json!(["set_property", "start", format!("{konum:.1}")]));
        cmd(json!(["set_property", "aid", if boy == 0 { self.ses.map_or(json!("auto"), |i| json!(i)) } else { json!("auto") }]));
        cmd(json!(["set_property", "sid", "no"]));
        cmd(json!(["set_property", "user-data/torbank/yayin", 1]));      // osc: intro/jenerik aralıkları kalsın
        cmd(json!(["loadfile", adres, "replace"]));
        self.simdi = boy;
        self.gecis = Some(Gecis { adres, boy: if boy == 0 { self.asil } else { boy }, konum, alt, el_kayma, basladi: Instant::now() });
    }

    fn gecildi(&mut self, ipc: &str, g: Gecis) {
        let cmd = |v: Value| crate::player::command(ipc, v);
        cmd(json!(["set_property", "start", "none"]));
        let gomulu = if self.simdi == 0 {
            cmd(json!(["set_property", "idle", "no"]));
            self.gomulu.take()
        } else {
            None
        };
        // videonun içindeki Türkçe altyazı küçük yayında yok: indirilen Türkçe açılır
        let yerine = self.simdi != 0 && self.gomulu.is_some() && !g.alt.harici.iter().any(|a| a.3);
        for (i, (dosya, ad, dil, secili)) in g.alt.harici.iter().enumerate() {
            let sec = gomulu.is_none() && (*secili || (yerine && i == 0));
            if yerine && i == 0 {
                self.yerine = Some(dosya.clone());
            }
            cmd(json!(["sub-add", dosya, if sec { "select" } else { "auto" }, ad, dil]));
        }
        if let Some(i) = gomulu {
            cmd(json!(["set_property", "sid", i]));
        } else if yerine && g.alt.harici.is_empty() {
            // hiç Türkçe inmemiş: yapay zekâ çevirisi istenir (play.rs)
            cmd(json!(["set_property", "user-data/torbank/ai", 2]));
        }
        if g.el_kayma {
            cmd(json!(["set_property", "user-data/torbank/el_kayma", 1]));
        }
        self.esik = Some((g.konum, Instant::now()));
        self.bildir(ipc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boy_adlari() {
        assert_eq!((boyu(3840.0), boyu(1920.0), boyu(1280.0), boyu(854.0)), (2160, 1080, 720, 480));
        assert_eq!((adi(2160), adi(720)), ("4K".into(), "720P".into()));
    }
}
