//! Birlikte izleme: davet bağlantısıyla aynı videoyu aynı anda izleme.
//!
//! Odayı üye açar ve bağlantıyı gönderir; bağlantıyı alan kişi üye olmadan bu
//! uygulamada (naphian://izle/<kod>) ya da tarayıcıda izler. Odadaki herkes durdurur,
//! başlatır ve sarar; son hareket geçerlidir. Sunucu tarafı: server/birlikte.py
//!
//! Bir iş parçacığı sunucuyu dinler (`dinle`), bir başkası oynatıcıyı ortak zamana
//! uydurur ve buradaki hareketleri gönderir (`esle`).

use crate::backend;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Ortak zamandan bu kadar uzaklaşan misafir sarılır (sn). Daha küçük fark, fark
/// edilmeyecek hız değişimiyle kapanır: sarmak yeniden yüklenme ve takılma demektir.
const KAYMA: f64 = 3.0;
/// Video bu kadar süre yüklenirse odaya haber verilir, herkes bekler
const TAKILMA: Duration = Duration::from_millis(1200);

/// Ortak zamana yetişmek (ya da onu beklemek) için oynatma hızı. `fark`: ortak zaman − buradaki.
/// `simdiki`: şu an uygulanan hız; düzeltme başladıysa fark iyice kapanana kadar sürer.
fn yetisme_hizi(fark: f64, simdiki: f64) -> f64 {
    let esik = if simdiki == 1.0 { 0.4 } else { 0.12 };
    let miktar = match fark.abs() {
        f if f < esik => 0.0,
        f if f < 1.0 => 0.04,
        _ => 0.1,
    };
    1.0 + miktar * fark.signum()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Medya {
    /// Tam adres ya da sunucumuzdaki yol ("/api/youtube/…")
    pub url: String,
    pub ses: Option<String>,
    pub ses_iz: i64,
    pub canli: bool,
    pub sure: f64,
    /// Dublaj başka kopyadan
    pub dis: Option<DisSes>,
}

/// Görüntü bir kopyadan, Türkçe ses başka kopyadan: görüntüdeki saniye = sesteki + kayma
#[derive(Clone, Debug, PartialEq)]
pub struct DisSes {
    pub url: String,
    pub kayma: f64,
    /// Türkçe sesin o dosyadaki sırası
    pub iz: usize,
}

impl DisSes {
    /// Oynatıcının (mpv) bu sesi açması için verilecekler
    pub fn mpv(&self) -> Vec<String> {
        vec![
            format!("--audio-files-append={}", self.url),
            format!("--audio-delay={:.3}", self.kayma),
            // menüden görüntünün kendi sesine geçilirse kaydırma kalkar (torbank-osc.lua)
            format!("--script-opts-append=torbank-seskayma={:.3}", self.kayma),
            "--alang=tr,tur,tr-TR".into(),
        ]
    }
}

/// Odadaki davetli
#[derive(Clone, Debug)]
pub struct Kisi {
    pub ad: String,
    /// Sıradaki film onda yüzde kaç hazır (bildirmediyse `None`)
    pub hazir: Option<i64>,
}

/// Odanın son bilinen durumu
#[derive(Clone, Debug)]
pub struct Durum {
    pub sira: i64,
    pub baslik: String,
    pub sahip: String,
    pub medya_no: i64,
    pub medya: Option<Medya>,
    /// Açanın sayfasında durduğu, birazdan açılacak film
    pub sirada: Option<String>,
    alt_no: i64,
    pub oynuyor: bool,
    konum: f64,
    an: Instant,
    /// Odadaki misafirlerin adları
    pub sirada_no: i64,
    pub kisiler: Vec<Kisi>,
    /// Videosu yüklendiği için beklenenler: (kişi, ad)
    bekleyen: Vec<(String, String)>,
    olay: Option<Olay>,
}

#[derive(Clone, Debug)]
struct Olay {
    sira: i64,
    tur: String,
    kisi: String,
    ad: String,
}

impl Durum {
    /// Ortak zaman şu an
    pub fn simdi(&self) -> f64 {
        self.konum + if self.oynuyor { self.an.elapsed().as_secs_f64() } else { 0.0 }
    }

    fn oku(v: &Value) -> Option<Durum> {
        let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let n = |v: &Value, k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0);
        let medya = v.get("medya").filter(|m| m.is_object()).map(|m| Medya {
            url: s(m, "url"),
            ses: m.get("ses").and_then(Value::as_str).map(String::from),
            ses_iz: n(m, "ses_iz"),
            canli: m.get("canli").and_then(Value::as_bool).unwrap_or(false),
            sure: m.get("sure").and_then(Value::as_f64).unwrap_or(0.0),
            dis: m.get("dis_ses").and_then(Value::as_str).map(|u| DisSes {
                url: u.to_string(),
                kayma: m.get("dis_kayma").and_then(Value::as_f64).unwrap_or(0.0),
                iz: 0,
            }),
        });
        let olay = v.get("olay").filter(|o| n(o, "sira") > 0).map(|o| Olay { sira: n(o, "sira"), tur: s(o, "tur"), kisi: s(o, "kisi"), ad: s(o, "ad") });
        Some(Durum {
            sira: v.get("sira")?.as_i64()?,
            baslik: s(v, "baslik"),
            sahip: s(v, "sahip"),
            medya_no: n(v, "medya_no"),
            medya,
            sirada: v.get("sirada").filter(|x| x.is_object()).map(|x| s(x, "baslik")),
            sirada_no: v.get("sirada").map_or(0, |x| n(x, "no")),
            alt_no: n(v, "alt_no"),
            oynuyor: v.get("oynuyor").and_then(Value::as_bool).unwrap_or(false),
            konum: v.get("konum").and_then(Value::as_f64).unwrap_or(0.0),
            an: Instant::now(),
            kisiler: v.get("kisiler").and_then(Value::as_array).into_iter().flatten().map(|k| Kisi { ad: s(k, "ad"), hazir: k.get("hazir").and_then(Value::as_i64) }).collect(),
            bekleyen: v.get("bekleyen").and_then(Value::as_array).into_iter().flatten().map(|k| (s(k, "kisi"), s(k, "ad"))).collect(),
            olay,
        })
    }
}

pub struct Oda {
    pub kod: String,
    /// Odayı açanın anahtarı (misafirde yok)
    anahtar: Option<String>,
    kisi: String,
    ad: String,
    durum: Mutex<Option<Durum>>,
    bitti: AtomicBool,
}

fn rasgele() -> String {
    use std::hash::{BuildHasher, Hasher};
    // RandomState her süreçte işletim sisteminin rastgele kaynağından beslenir
    let h = || std::collections::hash_map::RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", h(), h())
}

impl Oda {
    /// Yeni oda açar (üye gerekir).
    pub fn ac(ad: &str, haber: impl Fn() + Send + 'static) -> Result<Arc<Oda>, String> {
        let v = backend::birlikte_post("", json!({ "ad": ad, "baslik": "" }))?;
        let al = |k: &str| v.get(k).and_then(Value::as_str).map(String::from).ok_or("Sunucu davet kodu vermedi");
        let oda = Arc::new(Oda {
            kod: al("kod")?,
            anahtar: Some(al("anahtar")?),
            kisi: rasgele(),
            ad: ad.to_string(),
            durum: Mutex::new(None),
            bitti: AtomicBool::new(false),
        });
        oda.dinle(haber);
        Ok(oda)
    }

    /// Davete katılır (üyelik gerekmez).
    pub fn katil(kod: &str, ad: &str, haber: impl Fn() + Send + 'static) -> Result<Arc<Oda>, String> {
        let oda = Arc::new(Oda {
            kod: kod.to_string(),
            anahtar: None,
            kisi: rasgele(),
            ad: ad.to_string(),
            durum: Mutex::new(None),
            bitti: AtomicBool::new(false),
        });
        let d = oda.sor(0)?;
        oda.koy(d);
        oda.dinle(haber);
        Ok(oda)
    }

    pub fn baglanti(&self) -> String {
        format!("{}/izle/{}", backend::base_url(), self.kod)
    }

    pub fn acan(&self) -> bool {
        self.anahtar.is_some()
    }

    pub fn bitti(&self) -> bool {
        self.bitti.load(Ordering::Relaxed)
    }

    pub fn durum(&self) -> Option<Durum> {
        self.durum.lock().ok().and_then(|d| d.clone())
    }

    fn koy(&self, d: Durum) {
        if let Ok(mut g) = self.durum.lock() {
            *g = Some(d);
        }
    }

    /// Odadan çıkar; açan kişi çıkınca oda herkes için biter.
    pub fn kapat(&self) {
        if self.bitti.swap(true, Ordering::Relaxed) {
            return;
        }
        if let Some(a) = self.anahtar.clone() {
            let yol = format!("/{}/kapat", self.kod);
            std::thread::spawn(move || backend::birlikte_post(&yol, json!({ "anahtar": a })));
        }
    }

    fn sor(&self, sonra: i64) -> Result<Durum, String> {
        let kim = match &self.anahtar {
            Some(a) => format!("anahtar={}", urlencoding::encode(a)),
            None => format!("kisi={}&ad={}", self.kisi, urlencoding::encode(&self.ad)),
        };
        let v = backend::birlikte_get(&format!("/{}?{kim}&sonra={sonra}", self.kod))?;
        Durum::oku(&v).ok_or_else(|| "Sunucu yanıtı okunamadı".into())
    }

    /// Sunucudaki değişiklikleri arka planda izler.
    fn dinle(self: &Arc<Self>, haber: impl Fn() + Send + 'static) {
        let zayif = Arc::downgrade(self);
        let mut sonra = self.durum().map_or(0, |d| d.sira);
        std::thread::spawn(move || {
            let mut hata = 0u32;
            while let Some(oda) = zayif.upgrade() {
                if oda.bitti() {
                    return;
                }
                match oda.sor(sonra) {
                    Ok(d) => {
                        hata = 0;
                        let yeni = d.sira != sonra;
                        sonra = d.sira;
                        // değişmeyen yanıt da konur: zaman bilgisi tazelenir
                        oda.koy(d);
                        if yeni {
                            haber();
                        }
                    }
                    Err(e) => {
                        hata += 1;
                        // oda kapanmış ya da sunucu uzun süredir yok
                        if e.contains("bitmiş") || e.contains("bitti") || hata > 40 {
                            oda.bitti.store(true, Ordering::Relaxed);
                            haber();
                            return;
                        }
                        drop(oda);
                        std::thread::sleep(Duration::from_secs(hata.min(5) as u64));
                    }
                }
            }
        });
    }

    /// Açan: odadaki videoyu değiştirir (None: şu an bir şey oynamıyor).
    fn medya_koy(&self, baslik: Option<&str>, m: Option<&Medya>, konum: f64, oynuyor: bool) -> Result<i64, String> {
        let medya = m.map(|m| {
            json!({
                "url": m.url, "ses": m.ses, "ses_iz": m.ses_iz.clamp(0, 60), "canli": m.canli, "sure": m.sure.max(0.0),
                "dis_ses": m.dis.as_ref().map(|d| &d.url), "dis_kayma": m.dis.as_ref().map_or(0.0, |d| d.kayma), "dis_iz": m.dis.as_ref().map_or(0, |d| d.iz),
            })
        });
        let v = backend::birlikte_put(
            &format!("/{}/medya", self.kod),
            json!({ "anahtar": self.anahtar, "baslik": baslik, "medya": medya, "konum": konum.max(0.0), "oynuyor": oynuyor }),
        )?;
        v.get("medya_no").and_then(Value::as_i64).ok_or_else(|| "Sunucu yanıtı okunamadı".into())
    }

    /// Açan bir filmin sayfasında: "İzle"ye basmadan misafirde yüklenmeye başlar.
    /// Sunucunun verdiği sıra numarasını döndürür.
    pub fn siraya_koy(&self, mut v: Value) -> Option<i64> {
        v["anahtar"] = json!(self.anahtar);
        match backend::birlikte_put(&format!("/{}/sirada", self.kod), v) {
            Ok(v) => v.get("no").and_then(Value::as_i64),
            Err(e) => {
                crate::hazirlik::kayit(&format!("sıradaki film bildirilemedi: {e}"));
                None
            }
        }
    }

    /// Misafir yeni başlayan videoyu yüklüyor: açılana kadar herkes beklesin.
    pub fn yukleniyor(&self, medya_no: i64) {
        self.bildir("takildi", true, 0.0, medya_no);
    }

    /// Hareketi herkese bildirir; sunucudaki sırasını döndürür.
    fn bildir(&self, tur: &str, oynuyor: bool, konum: f64, medya_no: i64) -> Option<i64> {
        backend::birlikte_post(
            &format!("/{}/durum", self.kod),
            json!({
                "kisi": self.kisi, "ad": self.ad, "tur": tur, "oynuyor": oynuyor, "konum": konum.max(0.0),
                "medya_no": medya_no, "anahtar": self.anahtar.clone().unwrap_or_default(),
            }),
        )
        .ok()?
        .get("sira")?
        .as_i64()
    }
}

/// Sunucumuzdaki akışlar göreli yazılır: misafirin sunucu adresi farklı olabilir.
fn goreli(url: &str) -> String {
    url.strip_prefix(&backend::base_url()).filter(|y| y.starts_with('/')).unwrap_or(url).to_string()
}

/// Oynatılan video ve altyazıları
pub struct Oynatma {
    pub ipc: String,
    pub baslik: String,
    pub url: String,
    pub ses: Option<String>,
    pub dis: Option<DisSes>,
    pub canli: bool,
    /// İndirilenler: oynatma başladıktan sonra dolabilir
    pub altyazilar: Arc<Mutex<Vec<PathBuf>>>,
    /// Misafir: odada oynayan videonun numarası
    pub medya_no: Option<i64>,
}

/// Oynatıcıdan bir anda okunan durum
#[derive(Clone, Copy, Debug)]
struct An {
    durdu: bool,
    konum: f64,
    hiz: f64,
    /// Arabellek dolarken ya da sararken konum güvenilir değil
    mesgul: bool,
}

/// Oynatıcıda kullanıcının yaptığı hareketi, kendi verdiğimiz komutlardan ayırır.
#[derive(Default)]
struct Izleyici {
    durdu: Option<bool>,
    son: Option<(f64, Instant)>,
    /// Bizim başlattığımız sarma: (hedef, ne zaman)
    sarma: Option<(f64, Instant)>,
}

impl Izleyici {
    fn bak(&mut self, a: An, simdi: Instant) -> Option<&'static str> {
        if let Some((hedef, ne)) = self.sarma {
            let vardi = !a.mesgul && (a.konum - hedef).abs() < 3.0;
            if vardi || simdi.duration_since(ne) > Duration::from_secs(12) {
                self.sarma = None;
                self.son = Some((a.konum, simdi));
            }
        }
        let mut h = None;
        if let Some((p, ne)) = self.son.filter(|_| self.sarma.is_none() && !a.mesgul) {
            let gecen = if a.durdu || self.durdu == Some(true) { 0.0 } else { simdi.duration_since(ne).as_secs_f64() * a.hiz };
            // durdurma/başlatma anında bir ölçümlük fark normal
            if (a.konum - p - gecen).abs() > 1.5 && (a.konum - p).abs() > 1.5 {
                h = Some("sar");
            }
        }
        if self.durdu.is_some_and(|d| d != a.durdu) {
            h = Some(if a.durdu { "durdur" } else { "oynat" });
        }
        self.durdu = Some(a.durdu);
        if self.sarma.is_none() && !a.mesgul {
            self.son = Some((a.konum, simdi));
        }
        h
    }
}

fn oku(ipc: &str) -> Option<An> {
    let v = crate::player::query_values(ipc, &["pause", "time-pos", "speed", "seeking", "paused-for-cache"])?;
    let b = |i: usize| v[i].as_ref().and_then(Value::as_bool).unwrap_or(false);
    Some(An {
        durdu: b(0),
        konum: v[1].as_ref()?.as_f64()?,
        hiz: v[2].as_ref().and_then(Value::as_f64).unwrap_or(1.0),
        mesgul: b(3) || b(4),
    })
}

fn saat(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Oynatıcı açıkken çalışır: odadaki hareketleri uygular, buradakileri gönderir.
/// Misafirde video değişirse ya da biterse oynatıcıyı kapatır.
pub fn esle(oda: &Oda, o: &Oynatma, dur: &AtomicBool) {
    let bitsin = || dur.load(Ordering::Relaxed) || oda.bitti();
    let komut = |v: Value| crate::player::command(&o.ipc, v);
    let yaz = |s: &str| {
        komut(json!(["show-text", s, 2500]));
    };
    let bekle = || std::thread::sleep(Duration::from_millis(200));

    // görüntü gelene kadar bekle: ortak zaman ancak o zaman başlar
    let ilk = loop {
        if bitsin() {
            return;
        }
        if let Some(a) = oku(&o.ipc).filter(|a| !a.mesgul) {
            break a;
        }
        bekle();
    };
    let medya_no = match o.medya_no {
        Some(n) => n,
        None => {
            let v = crate::player::query_values(&o.ipc, &["duration", "track-list"]).unwrap_or_default();
            let sure = v.first().and_then(|x| x.as_ref()).and_then(Value::as_f64).unwrap_or(0.0);
            let ses_iz = v.get(1).and_then(|x| x.as_ref()).map_or(0, secili_ses);
            let m = Medya {
                url: goreli(&o.url),
                ses: o.ses.as_deref().map(goreli),
                ses_iz: if o.dis.is_some() { 0 } else { ses_iz },
                dis: o.dis.clone(),
                canli: o.canli,
                sure: if o.canli { 0.0 } else { sure },
            };
            match oda.medya_koy(Some(&o.baslik), Some(&m), ilk.konum, !ilk.durdu) {
                Ok(n) => n,
                Err(e) => return yaz(&format!("Birlikte izleme başlatılamadı: {e}")),
            }
        }
    };

    let mut iz = Izleyici::default();
    let mut islenen = 0i64; // uygulanan son sunucu sırası
    let mut son_olay = oda.durum().and_then(|d| d.olay).map_or(0, |e| e.sira);
    let mut nabiz = Instant::now();
    let mut kayma: Option<Instant> = None;
    let mut alt = Altyazi::default();
    let mut hiz = 1.0; // bizim verdiğimiz yetişme hızı
    let mut takilma: Option<Instant> = None;
    // misafir açılırken odayı bekletmiş olabilir (yukleniyor): ilk görüntüde "hazir" der
    let mut bekletiyor = !oda.acan();
    let mut beklenen = false;
    if oda.acan() {
        alt.paylas(oda, o);
    } else {
        // misafir ortak duruma uyar; kendi açılışı hareket sayılmasın
        iz.durdu = None;
    }
    while !bitsin() {
        bekle();
        let d = oda.durum();
        if let Some(d) = &d {
            let baska = d.medya_no != medya_no;
            if !oda.acan() && (baska || d.medya.is_none()) {
                // kapanana kadar yinele (kapanınca dur işareti gelir)
                komut(json!(["quit"]));
                continue;
            }
        }
        let Some(a) = oku(&o.ipc) else { continue };
        let simdi = Instant::now();

        // 0) video yüklenirken takılınca herkes bekler; açılınca kaldığı yerden sürer
        if !o.canli {
            if !a.mesgul {
                takilma = None;
                if bekletiyor {
                    bekletiyor = false;
                    oda.bildir("hazir", true, a.konum, medya_no);
                }
            } else if !bekletiyor && simdi.duration_since(*takilma.get_or_insert(simdi)) > TAKILMA {
                bekletiyor = true;
                oda.bildir("takildi", true, a.konum, medya_no);
            }
        }

        // 1) buradaki hareket herkese gider
        if let Some(tur) = iz.bak(a, simdi) {
            if tur != "sar" || !o.canli {
                if let Some(s) = oda.bildir(tur, !a.durdu, a.konum, medya_no) {
                    islenen = islenen.max(s);
                }
            }
            kayma = None;
            nabiz = Instant::now();
            continue;
        }
        let Some(d) = d.filter(|d| d.medya_no == medya_no) else { continue };

        // 2) odadaki yeni durum oynatıcıya uygulanır
        if d.sira > islenen {
            islenen = d.sira;
            // yalnız gerçek hareket sardırır; katılan, ayrılan ya da yenilenen altyazı değil
            let mut hareket = false;
            if let Some(e) = d.olay.as_ref().filter(|e| e.sira > son_olay) {
                son_olay = e.sira;
                hareket = matches!(e.tur.as_str(), "durdur" | "oynat" | "sar");
                if e.kisi != oda.kisi && !e.kisi.is_empty() {
                    match e.tur.as_str() {
                        "durdur" => yaz(&format!("{} durdurdu", e.ad)),
                        "oynat" => yaz(&format!("{} devam ettirdi", e.ad)),
                        "sar" => yaz(&format!("{} {} konumuna sardı", e.ad, saat(d.simdi()))),
                        "katildi" => yaz(&format!("{} katıldı", e.ad)),
                        "ayrildi" => yaz(&format!("{} ayrıldı", e.ad)),
                        _ => {}
                    }
                }
            }
            if !d.bekleyen.is_empty() {
                beklenen = true;
                let adlar: Vec<&str> = d.bekleyen.iter().filter(|(k, _)| *k != oda.kisi).map(|(_, ad)| ad.as_str()).collect();
                if adlar.is_empty() {
                    yaz("Video yükleniyor, herkes seni bekliyor");
                } else {
                    yaz(&format!("{} bekleniyor…", adlar.join(", ")));
                }
            } else if std::mem::take(&mut beklenen) && d.oynuyor {
                yaz("Devam ediyor");
            }
            if a.durdu == d.oynuyor {
                // oynatıcı uymadan devam edilirse eski hâli kullanıcının hareketi sanılır
                for _ in 0..8 {
                    komut(json!(["set_property", "pause", !d.oynuyor]));
                    std::thread::sleep(Duration::from_millis(40));
                    if oku(&o.ipc).is_none_or(|x| x.durdu != d.oynuyor) {
                        break;
                    }
                }
                iz.durdu = Some(!d.oynuyor);
            }
            let sinir = match (hareket, d.oynuyor) {
                (true, true) => 1.2,
                (true, false) => 0.4,
                _ => KAYMA,
            };
            if !o.canli && iz.sarma.is_none() && (a.konum - d.simdi()).abs() > sinir {
                sar(&komut, &mut iz, d.simdi());
            }
        } else if !oda.acan() && !o.canli {
            // 3) misafir zamanla kaydıysa (arabellek, takılma) ortak zamana döner
            let uzak = !a.mesgul && iz.sarma.is_none() && d.oynuyor && (a.konum - d.simdi()).abs() > KAYMA;
            match (uzak, kayma) {
                (false, _) => kayma = None,
                (true, None) => kayma = Some(simdi),
                (true, Some(t)) if simdi.duration_since(t) > Duration::from_millis(1500) => {
                    sar(&komut, &mut iz, d.simdi());
                    kayma = None;
                }
                _ => {}
            }
            // küçük fark sarmadan kapanır
            if !a.mesgul && iz.sarma.is_none() {
                let yeni = if d.oynuyor && !a.durdu && !uzak { yetisme_hizi(d.simdi() - a.konum, hiz) } else { 1.0 };
                if yeni != hiz {
                    hiz = yeni;
                    komut(json!(["set_property", "speed", hiz]));
                }
            }
        }

        // 4) açan kişi: ortak zaman onun oynatıcısını izler, altyazısı paylaşılır
        if oda.acan() {
            if nabiz.elapsed() > Duration::from_secs(4) && iz.sarma.is_none() {
                nabiz = Instant::now();
                if !o.canli {
                    oda.bildir("nabiz", !a.durdu, a.konum, medya_no);
                }
                alt.paylas(oda, o);
            }
        } else {
            alt.al(oda, o, d.alt_no);
        }
    }
    // yetişme hızı film odasız sürerken kalmasın
    if hiz != 1.0 {
        komut(json!(["set_property", "speed", 1.0]));
    }
    if oda.bitti() && !oda.acan() && !dur.load(Ordering::Relaxed) {
        yaz("Birlikte izleme bitti, tek başına devam edebilirsin");
    }
}

/// Açanın oynatıcısı kapandı: misafirler beklemeye geçer.
pub fn ara_ver(oda: &Oda) {
    if oda.acan() && !oda.bitti() {
        let _ = oda.medya_koy(None, None, 0.0, false);
    }
}

fn sar(komut: &impl Fn(Value) -> bool, iz: &mut Izleyici, hedef: f64) {
    komut(json!(["seek", hedef, "absolute+exact"]));
    iz.sarma = Some((hedef, Instant::now()));
}

/// Seçili ses izinin videodaki sırası (0'dan)
fn secili_ses(izler: &Value) -> i64 {
    izler
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t.get("type").and_then(Value::as_str) == Some("audio"))
        .position(|t| t.get("selected").and_then(Value::as_bool) == Some(true))
        .unwrap_or(0) as i64
}

#[derive(Default)]
struct Altyazi {
    /// Açan: son gönderilen metin
    giden: Option<String>,
    /// Misafir: alınan son altyazının numarası ve dosyası
    no: i64,
    dosya: Option<PathBuf>,
}

impl Altyazi {
    fn paylas(&mut self, oda: &Oda, o: &Oynatma) {
        let Some(v) = crate::player::query_values(&o.ipc, &["sid", "current-tracks/sub/external-filename", "sub-delay", "sub-speed"]) else { return };
        let acik = v[0].as_ref().is_some_and(|x| x.is_i64());
        let secili = v[1].as_ref().and_then(Value::as_str).map(PathBuf::from);
        // videonun içindeki altyazı tarayıcıya gitmez: yerine indirilenlerin ilki
        let yol = if acik { secili.or_else(|| o.altyazilar.lock().ok().and_then(|l| l.first().cloned())) } else { None };
        let kayma = v[2].as_ref().and_then(Value::as_f64).unwrap_or(0.0);
        let hiz = v[3].as_ref().and_then(Value::as_f64).unwrap_or(1.0);
        let metin = yol.and_then(|p| std::fs::read_to_string(p).ok()).map(|t| kaydir(&t, kayma, hiz)).unwrap_or_default();
        if metin.len() > 800_000 || self.giden.as_ref() == Some(&metin) || (self.giden.is_none() && metin.is_empty()) {
            return;
        }
        if backend::birlikte_put(&format!("/{}/alt", oda.kod), json!({ "anahtar": oda.anahtar, "srt": metin })).is_ok() {
            self.giden = Some(metin);
        }
    }

    fn al(&mut self, oda: &Oda, o: &Oynatma, no: i64) {
        if no == self.no || no == 0 {
            return;
        }
        self.no = no;
        let Ok(v) = backend::birlikte_get(&format!("/{}/alt", oda.kod)) else {
            self.no = 0; // bir sonraki turda yeniden dene
            return;
        };
        let srt = v.get("srt").and_then(Value::as_str).unwrap_or("");
        let p = std::env::temp_dir().join(format!("naphian-birlikte-{}.srt", oda.kisi));
        if std::fs::write(&p, srt).is_err() {
            return;
        }
        let yol = p.display().to_string();
        if self.dosya.is_none() {
            crate::player::command(&o.ipc, json!(["sub-add", yol, "select", "Ortak altyazı", "tr"]));
            // açanda zaten sese oturtuldu: yerel eşitleme karışmasın
            crate::player::command(&o.ipc, json!(["script-message", "torbank-autosync", "sunucu", yol]));
            self.dosya = Some(p);
        } else if let Some(id) = iz_no(&o.ipc, &p) {
            crate::player::altyazi_yenile(&o.ipc, id);
        }
    }
}

fn iz_no(ipc: &str, p: &Path) -> Option<i64> {
    let l = crate::player::query_values(ipc, &["track-list"])?.remove(0)?;
    l.as_array()?.iter().find_map(|t| {
        let e = t.get("external-filename")?.as_str()?;
        (Path::new(e).file_name() == p.file_name()).then(|| t.get("id")?.as_i64())?
    })
}

/// SRT zamanlarını oynatıcıdaki altyazı gecikmesi ve hızına göre yazar.
fn kaydir(srt: &str, sn: f64, hiz: f64) -> String {
    if sn.abs() < 0.01 && (hiz - 1.0).abs() < 1e-5 {
        return srt.to_string();
    }
    let bir = |z: &str| -> Option<String> {
        let (hms, ms) = z.trim().split_once([',', '.'])?;
        let p: Vec<f64> = hms.split(':').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
        let [h, m, s] = p[..] else { return None };
        let ms: f64 = ms.split_whitespace().next()?.parse().ok()?;
        let t = (((h * 3600.0 + m * 60.0 + s + ms / 1000.0) * hiz + sn).max(0.0) * 1000.0).round() as u64;
        Some(format!("{:02}:{:02}:{:02},{:03}", t / 3_600_000, t / 60_000 % 60, t / 1000 % 60, t % 1000))
    };
    srt.lines()
        .map(|l| {
            let yeni = l.split_once("-->").and_then(|(a, b)| Some(format!("{} --> {}", bir(a)?, bir(b)?)));
            yeni.unwrap_or_else(|| l.to_string())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ------------------------------------------------------------ davet bağlantısı

/// "naphian://izle/<kod>" ya da "https://…/izle/<kod>" → kod
pub fn davet_kodu(s: &str) -> Option<String> {
    let s = s.trim();
    let yol = s.strip_prefix("naphian://").or_else(|| s.strip_prefix("https://").and_then(|x| x.split_once('/')).map(|x| x.1))?;
    let kod: String = yol.strip_prefix("izle/")?.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    (8..=40).contains(&kod.len()).then_some(kod)
}

fn davet_dosyasi() -> PathBuf {
    std::env::temp_dir().join("naphian-davet.txt")
}

/// Bırakılan daveti alır (başka bir kopyanın yazdığı). Bir dakikadan eskisi atılır.
fn davet_al() -> Option<String> {
    let p = davet_dosyasi();
    let yas = std::fs::metadata(&p).ok()?.modified().ok()?.elapsed().unwrap_or_default();
    let s = std::fs::read_to_string(&p).ok()?;
    std::fs::remove_file(&p).ok()?;
    if yas > Duration::from_secs(60) {
        return None;
    }
    davet_kodu(&s)
}

/// Uygulama açıkken tıklanan davetleri bekler.
pub fn davet_bekle(gelen: impl Fn(String) + Send + 'static) {
    if crate::config::DENEME {
        return; // davetler asıl uygulamaya gider
    }
    std::thread::spawn(move || loop {
        if let Some(k) = davet_al() {
            gelen(k);
        }
        std::thread::sleep(Duration::from_millis(500));
    });
}

/// Davetle açıldık ve uygulama zaten açıksa daveti ona verir (true: bu kopya kapansın).
#[cfg(windows)]
pub fn acik_olana_ver(davet: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE};
    if tek::baska_acik() && std::fs::write(davet_dosyasi(), davet).is_ok() {
        let ad: Vec<u16> = "Watch Naphian\0".encode_utf16().collect();
        unsafe {
            let h = FindWindowW(std::ptr::null(), ad.as_ptr());
            if !h.is_null() {
                if IsIconic(h) != 0 {
                    ShowWindow(h, SW_RESTORE);
                }
                SetForegroundWindow(h);
            }
        }
        return true;
    }
    false
}
#[cfg(not(windows))]
pub fn acik_olana_ver(_davet: &str) -> bool {
    false
}

/// "Uygulama açık" işareti: süreç kapanınca Windows kendiliğinden kaldırır.
#[cfg(windows)]
mod tek {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    fn ad() -> Vec<u16> {
        "Local\\WatchNaphian-acik\0".encode_utf16().collect()
    }

    pub fn baska_acik() -> bool {
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, ad().as_ptr());
            let var = GetLastError() == ERROR_ALREADY_EXISTS;
            if !h.is_null() {
                CloseHandle(h);
            }
            var
        }
    }

    pub fn isaretle() {
        // tutamaç bilerek bırakılmaz: uygulama kapanana kadar açık kalmalı
        unsafe { CreateMutexW(std::ptr::null(), 0, ad().as_ptr()) };
    }
}

/// naphian:// bağlantılarını bu uygulamaya bağlar (yalnız bu kullanıcı için, yönetici
/// izni gerekmez). Uygulama taşınırsa bir sonraki açılışta yeni yeri yazılır.
#[cfg(windows)]
pub fn baglantiyi_kaydet() {
    use windows_sys::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    tek::isaretle();
    let Ok(exe) = std::env::current_exe() else { return };
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let koy = |yol: &str, ad: Option<&str>, deger: &str| {
        let (yol, deger) = (w(yol), w(deger));
        let ad = ad.map(w);
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                yol.as_ptr(),
                ad.as_ref().map_or(std::ptr::null(), |a| a.as_ptr()),
                REG_SZ,
                deger.as_ptr() as _,
                (deger.len() * 2) as u32,
            );
        }
    };
    koy(r"Software\Classes\naphian", None, "URL:Watch Naphian");
    koy(r"Software\Classes\naphian", Some("URL Protocol"), "");
    koy(r"Software\Classes\naphian\shell\open\command", None, &format!("\"{}\" \"%1\"", exe.display()));
}
#[cfg(not(windows))]
pub fn baglantiyi_kaydet() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn davet_baglantilari() {
        assert_eq!(davet_kodu("naphian://izle/Jvh8zyrEf2xK").as_deref(), Some("Jvh8zyrEf2xK"));
        assert_eq!(davet_kodu("naphian://izle/Jvh8zyrEf2xK/").as_deref(), Some("Jvh8zyrEf2xK"));
        assert_eq!(davet_kodu("https://film.xanaphian.com/izle/a-b_c123456").as_deref(), Some("a-b_c123456"));
        assert_eq!(davet_kodu("naphian://baska/Jvh8zyrEf2xK"), None);
        assert_eq!(davet_kodu("naphian://izle/kisa"), None);
        assert_eq!(davet_kodu("--wid=3"), None);
    }

    #[test]
    fn altyazi_kaydirma() {
        let s = "1\n00:00:01,000 --> 00:00:02,500\nMerhaba\n";
        assert_eq!(kaydir(s, 1.25, 1.0), "1\n00:00:02,250 --> 00:00:03,750\nMerhaba");
        assert_eq!(kaydir(s, -5.0, 1.0), "1\n00:00:00,000 --> 00:00:00,000\nMerhaba");
        assert_eq!(kaydir(s, 0.0, 1.0), s);
        assert_eq!(kaydir(s, 1.0, 2.0), "1\n00:00:03,000 --> 00:00:06,000\nMerhaba");
    }

    #[test]
    fn kucuk_fark_hizla_kapanir() {
        assert_eq!(yetisme_hizi(0.3, 1.0), 1.0);
        assert_eq!(yetisme_hizi(0.5, 1.0), 1.04);
        // başlayan düzeltme eşiğin hemen altında bırakılmaz
        assert_eq!(yetisme_hizi(0.3, 1.04), 1.04);
        assert_eq!(yetisme_hizi(0.1, 1.04), 1.0);
        assert_eq!(yetisme_hizi(2.0, 1.0), 1.1);
        assert_eq!(yetisme_hizi(-2.0, 1.0), 0.9);
    }

    #[test]
    fn hareketler_ayrilir() {
        let t = Instant::now();
        let sn = |s: f64| t + Duration::from_secs_f64(s);
        let a = |durdu, konum| An { durdu, konum, hiz: 1.0, mesgul: false };
        let mut i = Izleyici::default();
        // açılış ve olağan akış hareket sayılmaz
        assert_eq!(i.bak(a(false, 10.0), sn(0.0)), None);
        assert_eq!(i.bak(a(false, 10.2), sn(0.2)), None);
        // geç okunan ölçüm sarma sanılmaz
        assert_eq!(i.bak(a(false, 15.2), sn(5.2)), None);
        // kullanıcı durdurdu, sardı, başlattı
        assert_eq!(i.bak(a(true, 15.3), sn(5.4)), Some("durdur"));
        assert_eq!(i.bak(a(true, 60.0), sn(5.6)), Some("sar"));
        assert_eq!(i.bak(a(false, 60.0), sn(5.8)), Some("oynat"));
        // bizim sarmamız geri yankılanmaz
        i.sarma = Some((200.0, sn(6.0)));
        assert_eq!(i.bak(a(false, 60.4), sn(6.2)), None);
        assert_eq!(i.bak(An { mesgul: true, ..a(false, 200.0) }, sn(6.4)), None);
        assert_eq!(i.bak(a(false, 200.1), sn(6.6)), None);
        assert_eq!(i.bak(a(false, 200.3), sn(6.8)), None);
        // arabellek takılması sarma değil
        assert_eq!(i.bak(An { mesgul: true, ..a(false, 200.3) }, sn(16.8)), None);
        assert_eq!(i.bak(a(false, 200.4), sn(17.0)), None);
    }
}

#[cfg(test)]
mod elle {
    use super::*;
    use crate::play::{self, Event, PlayOptions};
    use std::sync::mpsc::{channel, Sender};

    /// Elle çalıştırılır: çalışan sunucu ve açık oturum gerekir. Açan film sayfasındayken
    /// uygulamadaki misafirin bekleme kartı o filmin adını taşır (video açılmaz).
    #[test]
    #[ignore]
    fn misafir_siradakini_gorur() {
        let cfg = crate::config::Config::load();
        backend::set_base(&cfg);
        let oda = Oda::ac("Ali", || {}).expect("oda");
        let mis = Oda::katil(&oda.kod, "Veli", || {}).expect("katılma");
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (m, k) = (mis.clone(), cancel.clone());
        let is = std::thread::spawn(move || {
            play::misafir(&cfg, &m, None, k, move |e| {
                if let Event::Status(s) | Event::Bekle(s) | Event::Baslik(s) = e {
                    let _ = tx.send(s);
                }
            })
            .is_ok()
        });
        let bekle = |ne: &str| {
            let son = std::time::Instant::now() + Duration::from_secs(15);
            while std::time::Instant::now() < son {
                if rx.recv_timeout(Duration::from_secs(15)).is_ok_and(|s| s.contains(ne)) {
                    return;
                }
            }
            panic!("görünmedi: {ne}");
        };
        bekle("film seçiyor");
        for f in ["Dune", "Spider-Man"] {
            oda.siraya_koy(json!({ "baslik": f, "url": format!("https://yok.torbox.app/{}", f.len()) }));
            bekle(f);
            bekle("başlatınca burada açılacak");
        }
        cancel.store(true, Ordering::Relaxed);
        oda.kapat();
        is.join().unwrap();
    }

    /// Elle çalıştırılır: mpv, çalışan sunucu (TORBANK_BACKEND) ve açık oturum gerekir.
    /// TORBANK_TEST_YT=<video kimliği> cargo test birlikte::elle -- --ignored --nocapture
    #[test]
    #[ignore]
    fn iki_oynatici_esit_kalir() {
        let id = std::env::var("TORBANK_TEST_YT").expect("TORBANK_TEST_YT");
        let cfg = crate::config::Config::load();
        backend::set_base(&cfg);
        let dinleyen = |ad: &'static str, tx: Sender<String>| {
            move |e| match e {
                Event::Playing { ipc, .. } => tx.send(ipc.unwrap()).unwrap(),
                Event::Status(s) | Event::Bekle(s) | Event::Baslik(s) => println!("{ad}: {s}"),
                _ => {}
            }
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let oda = Oda::ac("Ali", || {}).expect("oda");
        println!("{}", oda.baglanti());
        let mis = Oda::katil(&oda.kod, "Veli", || {}).expect("katılma");

        let (atx, arx) = channel();
        let (btx, brx) = channel();
        let (c, o, k) = (cfg.clone(), oda.clone(), cancel.clone());
        let a_is = std::thread::spawn(move || {
            play::play_youtube(&c, &id, "Deneme", PlayOptions { oda: Some(o), ..Default::default() }, k, dinleyen("açan", atx)).is_ok()
        });
        let (c, m, k) = (cfg, mis.clone(), cancel.clone());
        let b_is = std::thread::spawn(move || play::misafir(&c, &m, None, k, dinleyen("misafir", btx)).map(|_| ()));
        let a = arx.recv_timeout(Duration::from_secs(90)).unwrap();
        let b = brx.recv_timeout(Duration::from_secs(60)).unwrap();
        let uyku = |s: u64| std::thread::sleep(Duration::from_secs(s));
        let fark = |ne: &str| {
            let (x, y) = (oku(&a).unwrap(), oku(&b).unwrap());
            println!("{ne}: açan {:.2} {} · misafir {:.2} {}", x.konum, x.durdu, y.konum, y.durdu);
            assert_eq!(x.durdu, y.durdu, "{ne}");
            assert!((x.konum - y.konum).abs() < 2.5, "{ne}");
            x
        };
        let komut = |ipc: &str, v: Value| assert!(crate::player::command(ipc, v));
        uyku(12);
        assert!(!fark("birlikte oynuyor").durdu);
        komut(&a, json!(["set_property", "pause", true]));
        uyku(3);
        assert!(fark("açan durdurdu").durdu);
        komut(&b, json!(["set_property", "pause", false]));
        uyku(3);
        assert!(!fark("misafir başlattı").durdu);
        komut(&b, json!(["seek", 200, "absolute"]));
        uyku(10);
        assert!(fark("misafir sardı").konum > 195.0);
        komut(&a, json!(["seek", -100, "relative"]));
        uyku(10);
        assert!(fark("açan sardı").konum < 150.0);
        komut(&b, json!(["set_property", "pause", true]));
        uyku(3);
        assert!(fark("misafir durdurdu").durdu);
        // dışarıdan (tarayıcıdan) denemek için bekleme
        uyku(std::env::var("TORBANK_TEST_BEKLE").ok().and_then(|x| x.parse().ok()).unwrap_or(0));
        // açan kapatınca misafirin oynatıcısı da kapanır, oda bekler
        komut(&a, json!(["quit"]));
        assert!(a_is.join().unwrap());
        uyku(4);
        assert!(oku(&b).is_none(), "misafirin oynatıcısı açık kaldı");
        assert!(mis.durum().unwrap().medya.is_none());
        oda.kapat();
        println!("son: {:?}", b_is.join().unwrap());
    }
}
