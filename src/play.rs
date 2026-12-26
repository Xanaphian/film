//! "İzle" akışı: TorBox'a ekle → hazır olmasını bekle → doğru dosyayı seç →
//! akış linkini al → altyazıları indir → oynatıcıyı aç.

use crate::birlikte::{self, Oda, Oynatma};
use crate::catalog::Target;
use crate::config::Config;
pub use crate::dosya_sec::{base_name, is_video, pick_file};
use crate::sources::Source;
use crate::torbox::{TbFile, TorBox};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// İzleme sırasında arayüze giden olaylar.
pub enum Event {
    Status(String),
    /// Oynatıcı açıldı
    Playing { player: String, url: String, note: String, ipc: Option<String>, embedded: bool },
    /// Konum / süre (saniye)
    Progress(f64, f64),
    /// Oynatıcıdaki tam ekran düğmesi
    Fullscreen(bool),
    /// Oynatırken altyazı boyutu / konumu değiştirildi: (sub-scale, alttan yükseklik %)
    SubLook(f32, u8),
    /// Seçilen kopyada beklenen ses yoktu, bu kopyaya geçildi
    Kopya(Source),
    /// Birlikte izlemede açılan videonun adı
    Baslik(String),
    /// Oynatıcı kapandı ama odada beklemeye devam ediliyor
    Bekle(String),
}

pub struct Outcome {
    pub url: String,
    pub player: Option<String>,
    pub note: String,
    pub position: Option<f64>,
    pub duration: Option<f64>,
    /// Seçilen dosya adı (devam ederken aynı dosyayı bulmak için)
    pub filename: Option<String>,
    /// Oynatıcıda seçilen (ya da jenerikte kendiliğinden geçilen) bölüm
    pub next: Option<Target>,
    /// Kopyada beklenen dilde ses çıkmadı, izlenmeden kapatıldı
    pub yanlis_ses: bool,
}

/// Dizinin bölümleri: oynatıcı açılırken hâlâ yükleniyor olabilir, hazır olunca verilir.
pub type Bolumler = Arc<std::sync::Mutex<Option<Vec<crate::catalog::Episode>>>>;

/// Sıradaki bölümü önceden hazırlayan iş
pub type SonrakiHazirla = Arc<dyn Fn(Target) + Send + Sync>;

#[derive(Default, Clone)]
pub struct PlayOptions {
    pub sonraki: Option<SonrakiHazirla>,
    pub wid: Option<i64>,
    pub start: Option<f64>,
    /// Dizide: bölüm listesi ve oynatılan bölüm (sezon, bölüm)
    pub bolumler: Option<Bolumler>,
    pub bolum: Option<(u32, u32)>,
    /// Beklenen ses dili: "tr" yabancı yapım dublajla, başka kod yapımın kendi diliyle izleniyor
    pub ses_dili: Option<String>,
    /// Video bu dilde ses taşımıyorsa hemen kapan (`Outcome::yanlis_ses`): başka kopya denenecek
    pub ses_sart: bool,
    /// Depodan izlenen kopya: verilirse oynatıcıda çözünürlük seçilebilir
    pub kopya: Option<crate::goruntu::Kopya>,
    /// Birlikte izleme odası (açıksa oynatma odadakilerle eşitlenir)
    pub oda: Option<Arc<Oda>>,
    /// Ayrı ses akışı (YouTube) ve canlı yayın mı: odaya bildirilir
    pub ses: Option<String>,
    /// Dublaj başka kopyadan ekleniyorsa odadakiler de oradan duyar
    pub dis: Option<birlikte::DisSes>,
    pub canli: bool,
    /// Davetle izlerken odadaki videonun numarası
    pub medya_no: Option<i64>,
}

/// Oynatılan bölümden sonraki bölüm
fn siradaki(opts: &PlayOptions) -> Option<Target> {
    let l = opts.bolumler.as_ref()?.lock().ok()?;
    let cur = opts.bolum?;
    l.as_ref()?.iter().filter(|e| (e.season, e.episode) > cur && e.season > 0).min_by_key(|e| (e.season, e.episode)).map(|e| e.target.clone())
}

/// Oynatıcıya verilecek bölüm listesi: {"cur":[s,e],"list":[[s,e,"ad"],…]}
fn bolum_json(list: &[crate::catalog::Episode], cur: (u32, u32)) -> String {
    let mut l: Vec<&crate::catalog::Episode> = list.iter().filter(|e| e.season > 0).collect();
    l.sort_by_key(|e| (e.season, e.episode));
    l.dedup_by_key(|e| (e.season, e.episode));
    let items: Vec<serde_json::Value> = l.iter().map(|e| serde_json::json!([e.season, e.episode, e.title])).collect();
    serde_json::json!({ "cur": [cur.0, cur.1], "list": items }).to_string()
}

/// Altyazıdaki son konuşmanın bittiği an (sn). Çeviri/reklam satırları sayılmaz.
/// Jeneriğin başladığı yeri tahmin etmekte kullanılır.
pub fn son_konusma(srt: &str) -> Option<f64> {
    const REKLAM: &[&str] = &[
        "sync", "subtit", "altyaz", "çeviri", "ceviri", "www.", "http", ".com", ".org", ".net", "opensub", "addic7ed",
        "translat", "download", "corrected", "ripped", "encoded",
    ];
    fn zaman(s: &str) -> Option<f64> {
        let s = s.split_whitespace().next()?;
        let (hms, ms) = s.split_once([',', '.'])?;
        let p: Vec<f64> = hms.split(':').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
        if p.len() != 3 {
            return None;
        }
        let ms: f64 = ms.trim().parse().ok()?;
        Some(p[0] * 3600.0 + p[1] * 60.0 + p[2] + ms / 10f64.powi(ms_digits(s)))
    }
    fn ms_digits(s: &str) -> i32 {
        s.split_once([',', '.']).map(|(_, m)| m.trim().len() as i32).unwrap_or(3)
    }
    let mut son: Option<f64> = None;
    let metin = srt.replace("\r\n", "\n");
    for blok in metin.split("\n\n") {
        let mut satirlar = blok.lines().map(str::trim).filter(|s| !s.is_empty()).skip_while(|s| !s.contains("-->"));
        let Some(z) = satirlar.next() else { continue };
        let yazi = satirlar.collect::<Vec<_>>().join(" ").to_lowercase();
        if yazi.is_empty() || REKLAM.iter().any(|r| yazi.contains(r)) {
            continue;
        }
        if let Some(b) = z.split("-->").nth(1).and_then(zaman) {
            son = Some(son.map_or(b, |x: f64| x.max(b)));
        }
    }
    son
}

/// Yapımın kendi dili (TMDB, ISO 639-1); bulunamazsa `None`.
fn orijinal_dil(target: &Target) -> Option<String> {
    if target.kitsu.is_some() {
        return Some("ja".into());
    }
    let tv = target.season.is_some();
    let id = crate::tmdb::find_imdb(target.imdb.as_deref()?, tv).ok()??;
    let d = crate::tmdb::extras(id, tv).ok()?.original_language;
    (d.len() == 2 && d != "xx").then_some(d)
}

/// Kaynağı açar. Altyazılı izlemede ses hep yapımın kendi dilidir, dublajda Türkçe:
/// kopyada o dilde ses yoksa kapatılıp sıradaki uygun kopya denenir.
pub fn watch(
    tb: &TorBox,
    cfg: &Config,
    target: &Target,
    source: &Source,
    opts: PlayOptions,
    cancel: Arc<AtomicBool>,
    emit: impl Fn(Event),
) -> Result<Outcome, String> {
    const EN_COK: usize = 4;
    let mut target = target.clone();
    if target.ses_dili.is_none() && !target.turkish {
        target.ses_dili = orijinal_dil(&target);
        if target.ses_dili.as_deref() == Some("tr") {
            (target.turkish, target.ses_dili) = (true, None);
        }
    }
    let dil = target.ses_dili.clone().filter(|_| !target.turkish);
    let mut denenen: Vec<String> = vec![];
    let mut adaylar: Option<Vec<Source>> = None;
    let mut simdiki = source.clone();
    loop {
        let ses_sart = dil.is_some() && denenen.len() < EN_COK;
        let o = watch_bir(tb, cfg, &target, &simdiki, PlayOptions { ses_sart, ..opts.clone() }, cancel.clone(), &emit);
        let yanlis = o.as_ref().is_ok_and(|o| o.yanlis_ses);
        if !yanlis && (denenen.is_empty() || o.is_ok() || cancel.load(Ordering::Relaxed)) {
            return o;
        }
        denenen.push(simdiki.hash.clone());
        let dil = dil.as_deref().unwrap_or_default();
        emit(Event::Status(if target.dublaj() { "Bu kopyada Türkçe ses yok, başkası aranıyor…" } else { "Bu kopyada yapımın kendi sesi yok, başkası aranıyor…" }.into()));
        let l = adaylar.get_or_insert_with(|| {
            let l: Vec<Source> = crate::sources::find(tb, &target).0.into_iter().filter(|s| s.cached).collect();
            if target.dublaj() {
                crate::sources::dublajli(&l, true)
            } else {
                // adında o dil açıkça yazanlar önce denensin
                let (a, b): (Vec<Source>, Vec<Source>) = crate::sources::orijinal_sesli(&l, dil).into_iter().partition(|s| !s.sesler.is_empty());
                a.into_iter().chain(b).collect()
            }
        });
        let kalan: Vec<Source> = l.iter().filter(|s| !denenen.contains(&s.hash)).cloned().collect();
        simdiki = match crate::sources::best(&kalan, |s| cfg.quality_ok(&s.tags), true) {
            Some(s) if denenen.len() < EN_COK => s.clone(),
            // bulunamadı: kullanıcının seçtiği kopya eldeki sesle açılır
            _ => {
                let o = PlayOptions { ses_sart: false, ..opts.clone() };
                emit(Event::Kopya(source.clone()));
                return watch_bir(tb, cfg, &target, source, o, cancel, &emit);
            }
        };
        emit(Event::Kopya(simdiki.clone()));
    }
}

fn watch_bir(
    tb: &TorBox,
    cfg: &Config,
    target: &Target,
    source: &Source,
    opts: PlayOptions,
    cancel: Arc<AtomicBool>,
    emit: &impl Fn(Event),
) -> Result<Outcome, String> {
    let kopya = crate::goruntu::Kopya { hash: source.hash.clone(), target: target.clone() };
    let opts = PlayOptions { ses_dili: target.ses_dili.clone().filter(|_| !target.turkish), kopya: Some(kopya), ..opts };
    let t0 = Instant::now();
    let bolum = target.season.zip(target.episode);
    // bölüm biterken sıradakinin bağlantısı ve altyazısı hazırlanır
    let sonraki: Option<SonrakiHazirla> = bolum.map(|_| {
        let (tb, cfg, t) = (tb.clone(), cfg.clone(), target.clone());
        Arc::new(move |s: Target| {
            let s = Target { turkish: t.turkish, ses_dili: t.ses_dili.clone(), ..s };
            crate::hazirlik::sonraki(&tb, &cfg, &s);
        }) as SonrakiHazirla
    });
    let opts = PlayOptions { sonraki, ..opts };
    // film sayfasında hazırlandıysa beklemeden açılır
    let hazir = crate::hazirlik::hazir_baglanti(target, &source.hash);
    crate::hazirlik::kayit(&format!("izle: {} ms · {}", t0.elapsed().as_millis(), if hazir.is_some() { "hazırdı" } else { "hazır değildi" }));
    let (url, filename) = if let Some(b) = hazir {
        (b.url, b.filename)
    } else {
        emit(Event::Status("TorBox'a ekleniyor…".into()));
        let id = tb.add_magnet(&source.magnet(), &source.hash)?;

        let start = Instant::now();
        let torrent = loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("İptal edildi".into());
            }
            let t = durum_sor(tb, id, &cancel)?;
            if t.ready() && !t.files.is_empty() {
                break t;
            }
            let pct = if t.progress <= 1.0 { t.progress * 100.0 } else { t.progress };
            emit(Event::Status(format!(
                "TorBox hazırlıyor · %{:.0} · {}/s (önbellekte değildi, ilk kez indiriliyor)",
                pct,
                crate::sources::human_size(t.download_speed)
            )));
            if start.elapsed() > Duration::from_secs(60 * 60) {
                return Err("TorBox 1 saatte hazırlayamadı; daha fazla seed'li bir kaynak deneyin.".into());
            }
            std::thread::sleep(Duration::from_secs(3));
        };

        let file = pick_file(&torrent.files, target, source.filename.as_deref())
            .ok_or("Torrentte oynatılabilir dosya yok")?;
        let filename = base_name(file);
        emit(Event::Status(format!("Akış linki alınıyor · {filename}")));
        let url = tb.stream_link(id, file.id)?;
        (url, filename)
    };
    if cancel.load(Ordering::Relaxed) {
        return Err("İptal edildi".into());
    }
    // Dublaj yalnız düşük kalitede varsa: görüntü daha iyi kopyadan, Türkçe ses bu kopyadan.
    // Film sayfasında hazırlandıysa hemen olur; yoksa ilk ölçüm en çok 25 sn beklenir. Yetişmezse
    // dublajlı kopya oynar, ölçüm arkada sürer (sonraki açılışta olur).
    let vlc = cfg.player.to_lowercase().contains("vlc");
    let birlesik = if target.dublaj() && !vlc {
        crate::hazirlik::birlesik(target, &source.hash, Duration::ZERO).or_else(|| {
            emit(Event::Status("Daha iyi görüntü hazırlanıyor…".into()));
            let (bitti, bekle) = std::sync::mpsc::channel();
            let (tb, cfg, t, s) = (tb.clone(), cfg.clone(), target.clone(), source.clone());
            std::thread::spawn(move || {
                crate::hazirlik::birlesik_hazirla(&tb, &cfg, &t, &s, &crate::hazirlik::kaynaklar(&tb, &t).0);
                let _ = bitti.send(());
            });
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_secs(25) && !cancel.load(Ordering::Relaxed) {
                if !matches!(bekle.recv_timeout(Duration::from_millis(100)), Err(std::sync::mpsc::RecvTimeoutError::Timeout)) {
                    break;
                }
            }
            crate::hazirlik::birlesik(target, &source.hash, Duration::ZERO)
        })
    } else {
        None
    };
    let mut extra = Vec::new();
    let (url, filename, hash, opts) = match birlesik {
        Some(b) => {
            emit(Event::Status(format!("Görüntü {} kopyadan, Türkçe ses dublajlı kopyadan", b.kalite)));
            extra.extend(b.ses.mpv());
            // çözünürlük değiştirilirse ayrı ses kopmasın; Türkçe ses zaten var
            (b.url, b.filename, b.hash, PlayOptions { kopya: None, ses_sart: false, dis: Some(b.ses), ..opts })
        }
        None => (url, filename, source.hash.clone(), opts),
    };

    // Altyazılar arka planda iner; oynatıcı onları beklemeden açılır (run_player ekler)
    let (gonder, gelen) = std::sync::mpsc::channel();
    {
        let tb = tb.clone();
        let (url, filename, target, hash) = (url.clone(), filename.clone(), target.clone(), hash.clone());
        let bas = opts.start.unwrap_or(0.0);
        std::thread::spawn(move || {
            let g = match crate::hazirlik::hazir_altyazi(&target, &hash) {
                Some(g) => {
                    if !g.oturdu {
                        dinlemeyi_baslat(&url, &g.hint, bas);
                    }
                    g
                }
                None => altyazi_indir(&tb, &url, filename, &target, &hash, Some(bas)),
            };
            let _ = gonder.send(g);
        });
    }

    let title = match (target.season, target.episode) {
        (Some(s), Some(e)) => format!("{} · S{s:02}E{e:02}", target.title),
        _ => target.title.clone(),
    };
    if let Some((kitsu, ep)) = &target.kitsu {
        emit(Event::Status("İntro bilgisi alınıyor…".into()));
        if let Some(o) = crate::skip::to_opt(&crate::skip::anime(kitsu, *ep)) {
            extra.push(o);
        }
    }
    // Türk yapımı: Türkçe ses; diğerlerinde Türkçe altyazı yapay zekâyla hazırlanır
    if target.turkish {
        extra.push("--alang=tr,tur,tr-TR".into());
    }
    let auto_ai = cfg.sub_auto && cfg.ai_subs && !target.turkish && !crate::backend::token().is_empty();
    // Oynatma eşitlemeyi beklemez: düzeltme oynarken gelir (start_sub_sync)
    if cancel.load(Ordering::Relaxed) {
        return Err("İptal edildi".into());
    }
    // VLC'ye altyazı yalnız açılırken verilebilir
    let hazir = if vlc { gelen.recv().ok() } else { None };
    if vlc {
        return run_player(cfg, &url, &title, &hazir.map(|g| turkceler(&g.subs)).unwrap_or_default(), opts, cancel, emit, String::new(), Some(filename), extra, false, None);
    }
    run_player(cfg, &url, &title, &[], opts, cancel, emit, "Altyazı yükleniyor…".into(), Some(filename), extra, auto_ai, Some(gelen))
}

/// Oynatma başladıktan sonra gelen altyazılar
#[derive(Clone)]
pub struct GecAltyazi {
    hint: crate::subs::VideoHint,
    subs: Vec<std::path::PathBuf>,
    pub note: String,
    /// videonun içindeki altyazının zamanlarına oturtuldu: sesin dinlenmesine gerek yok
    pub oturdu: bool,
}

/// Yalnız Türkçe altyazı gösterilir. İngilizcesi Türkçesi yoksa çevrilmek, varsa
/// zamanlamayı karşılaştırmak için iner; oynatıcıya hiç verilmez.
pub fn altyazi_dilleri() -> Vec<String> {
    vec!["tur".into(), "eng".into()]
}

fn turkceler(subs: &[std::path::PathBuf]) -> Vec<std::path::PathBuf> {
    subs.iter().filter(|p| sub_lang(p) == "tur").cloned().collect()
}

/// `bas`: oynatmanın başlayacağı yer; verilirse sunucu orayı dinlemeye hemen başlar
/// (yalnız hazırlanırken verilmez: bakılan her film dinlenmesin).
pub fn altyazi_indir(tb: &TorBox, url: &str, filename: String, target: &Target, hash: &str, bas: Option<f64>) -> GecAltyazi {
    let mut hint = crate::subs::VideoHint { filename: Some(filename), ..Default::default() };
    if let Some((h, size)) = crate::subs::moviehash(url) {
        hint.hash = Some(h);
        hint.size = Some(size);
    }
    // videonun içindeki altyazının zamanları biliniyorsa dosyalar ona göre oturtulur
    let dosya = crate::icizler::dosya(url).and_then(|d| match d.cizelge {
        Some(_) => Some(d),
        None if target.turkish || target.dublaj() => None, // altyazı açılmayacak
        None => crate::hazirlik::kardes(tb, target, hash, d.sure),
    });
    if let Some((subs, note)) = dosya.and_then(|d| icine_gore(d.cizelge.as_ref()?, target, &hint)) {
        return GecAltyazi { hint, subs, note, oturdu: true };
    }
    // yoksa altyazılar inerken sunucu başlangıç yerini dinlemeye başlasın
    if let Some(b) = bas {
        dinlemeyi_baslat(url, &hint, b);
    }
    let (subs, note) = match crate::subs::download(target, &altyazi_dilleri(), 3, &hint) {
        Ok(s) => {
            let n = not_metni(&s);
            (s, n)
        }
        Err(e) => (vec![], format!("Altyazı alınamadı: {e}")),
    };
    GecAltyazi { hint, subs, note, oturdu: false }
}

fn not_metni(subs: &[std::path::PathBuf]) -> String {
    match turkceler(subs).len() {
        0 => "Türkçe altyazı bulunamadı".to_string(),
        n => format!("{n} Türkçe altyazı eklendi"),
    }
}

/// Altyazıları videonun içindeki zamanlara oturtur; uymayanlar (başka bölüm, yapım) atılır.
/// Uyan Türkçe altyazı yoksa `None`: karar sunucuya (sese) kalır.
fn icine_gore(c: &crate::icizler::Cizelge, target: &Target, hint: &crate::subs::VideoHint) -> Option<(Vec<std::path::PathBuf>, String)> {
    use crate::icizler::Oturma;
    crate::hazirlik::kayit(&format!("videodaki altyazı: {} ({} satır)", c.dil, c.baslar.len()));
    // özet gönderilmez: sunucu saklı (sesten bulunmuş) düzeltmeyi uygulamadan ham dosyayı versin
    let ham = crate::subs::VideoHint { hash: None, ..hint.clone() };
    let subs = crate::subs::download(target, &altyazi_dilleri(), 5, &ham).ok()?;
    let turkce_vardi = !turkceler(&subs).is_empty();
    let uyum: Vec<Option<crate::icizler::Uyum>> = std::thread::scope(|s| {
        let isler: Vec<_> = subs
            .iter()
            .map(|p| {
                s.spawn(move || match crate::icizler::oturt(c, &std::fs::read_to_string(p).ok()?) {
                    Oturma::Duzeldi { srt, uyum, .. } => std::fs::write(p, srt).ok().map(|_| uyum),
                    Oturma::Dogru(uyum) => Some(uyum),
                    Oturma::Uymuyor => None,
                })
            })
            .collect();
        isler.into_iter().map(|h| h.join().ok().flatten()).collect()
    });
    let mut v: Vec<(std::path::PathBuf, crate::icizler::Uyum)> = subs.into_iter().zip(uyum).filter_map(|(p, u)| Some((p, u?))).collect();
    let mut sonuc = Vec::new();
    for dil in altyazi_dilleri() {
        let (mut l, kalan): (Vec<_>, Vec<_>) = v.into_iter().partition(|(p, _)| sub_lang(p) == dil);
        v = kalan;
        // sunucunun sırası korunur; başı eksik ya da en iyiden belirgin kötü oturanlar sona
        let en = l.iter().map(|x| x.1.tutan).fold(0.0, f64::max);
        let eksik = l.iter().map(|x| x.1.bas_eksik).min().unwrap_or(0);
        l.sort_by_key(|x| (x.1.tutan < en - 0.2, x.1.bas_eksik > eksik + 5));
        sonuc.extend(l.into_iter().take(3).map(|x| x.0));
    }
    let ilk = turkceler(&sonuc).first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    crate::hazirlik::kayit(&format!("videoya oturan: {} altyazı, {} Türkçe, açılan {ilk}", sonuc.len(), turkceler(&sonuc).len()));
    (!sonuc.is_empty() && turkceler(&sonuc).is_empty() != turkce_vardi).then(|| {
        let n = not_metni(&sonuc);
        (sonuc, n)
    })
}

fn dinlemeyi_baslat(url: &str, hint: &crate::subs::VideoHint, bas: f64) {
    if let (Some(video), false) = (video_key(hint), crate::backend::token().is_empty()) {
        let url = url.to_string();
        std::thread::spawn(move || {
            let _ = crate::backend::altyazi_esitle(&url, &video, bas, None, &[]);
        });
    }
}

/// Dublaj seçildiyse gerçekten Türkçe ses mi çalıyor? Dil etiketi yoksa kopyanın adına güvenilir.
fn dublaj_caliyor(ipc: &str) -> bool {
    let v = crate::player::query_values(ipc, &["current-tracks/audio/lang"]).unwrap_or_default();
    let dil = v.first().and_then(|x| x.as_ref()).and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
    dil.is_empty() || dil == "und" || dil == "tr" || dil == "tur" || dil.starts_with("tr-")
}

/// Videonun içinde tam bir Türkçe altyazı açık mı (torbank-osc.lua varsa onu seçer)
fn gomulu_turkce(ipc: &str) -> bool {
    let v = crate::player::query_values(ipc, &["current-tracks/sub/external", "current-tracks/sub/lang", "current-tracks/sub/title"]).unwrap_or_default();
    let gomulu = v.first().and_then(|x| x.as_ref()).and_then(|x| x.as_bool()) == Some(false);
    let yazi = |i: usize| v.get(i).and_then(|x| x.as_ref()).and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
    let (dil, ad) = (yazi(1), yazi(2));
    // yalnız tabela/yabancı replik taşıyan iz tam altyazının yerini tutmaz
    let eksik = ["forced", "sign", "song", "zorunlu"].iter().any(|e| ad.contains(e));
    gomulu && !eksik && (dil == "tr" || dil == "tur" || dil.starts_with("tr-"))
}

/// Türkçe altyazıları açık oynatıcıya ekler. İlki seçilir; videonun içindeki Türkçe
/// zaten açıksa ya da altyazı ayarlardan kapalıysa seçim değişmez.
/// `ac` yanlışsa (dublaj) altyazılar menüye eklenir ama açılmaz.
fn altyazi_ekle(ipc: &str, cfg: &Config, subs: &[std::path::PathBuf], ac: bool) {
    let uygun = gomulu_turkce(ipc);
    for (i, p) in turkceler(subs).iter().enumerate() {
        let sec = if i == 0 && ac && cfg.sub_auto && !uygun { "select" } else { "auto" };
        let ad = if i == 0 { "Türkçe".to_string() } else { format!("Türkçe {}", i + 1) };
        crate::player::command(ipc, serde_json::json!(["sub-add", p.display().to_string(), sec, ad, "tr"]));
    }
}

/// Videodaki ses izlerinin dil etiketleri (etiketsizse boş metin)
fn ses_izleri(ipc: &str) -> Vec<String> {
    crate::player::query_values(ipc, &["track-list"])
        .and_then(|mut v| v.remove(0))
        .and_then(|l| l.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter(|t| t.get("type").and_then(|x| x.as_str()) == Some("audio"))
        .map(|t| t.get("lang").and_then(|x| x.as_str()).unwrap_or("").to_string())
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn run_player(
    cfg: &Config,
    url: &str,
    title: &str,
    subs: &[std::path::PathBuf],
    opts: PlayOptions,
    cancel: Arc<AtomicBool>,
    emit: &impl Fn(Event),
    mut note: String,
    filename: Option<String>,
    extra: Vec<String>,
    auto_ai: bool,
    mut gec: Option<std::sync::mpsc::Receiver<GecAltyazi>>,
) -> Result<Outcome, String> {
    emit(Event::Status("Oynatıcı açılıyor…".into()));
    let dublaj = opts.ses_dili.as_deref() == Some("tr");
    let req = crate::player::PlayRequest {
        url,
        title,
        subs,
        start: opts.start,
        wid: if cfg.embed_player { opts.wid } else { None },
        extra: cfg
            .mpv_args()
            .into_iter()
            .chain(extra)
            .chain(opts.ses_dili.as_deref().map(|d| format!("--alang={}", crate::player::ses_dilleri(d))))
            // dublajda gömülü Türkçe altyazı kendiliğinden açılmasın
            .chain(dublaj.then(|| "--subs-with-matching-audio=no".to_string()))
            .chain(dublaj.then(|| "--script-opts-append=torbank-dublaj=1".to_string()))
            .chain(opts.canli.then(|| "--script-opts-append=torbank-canli=1".to_string()))
            // odada takılınca herkes bekler: biraz dolmadan başlayıp yeniden takılmasın
            .chain((opts.oda.is_some() && !opts.canli).then(|| "--cache-pause-wait=3".to_string()))
            .collect(),
    };
    let mut run = match crate::player::play(&cfg.player, &req) {
        Ok(r) => r,
        Err(e) => {
            return Ok(Outcome {
                url: url.to_string(),
                player: None,
                note: e,
                position: None,
                duration: None,
                filename,
                next: None,
                yanlis_ses: false,
            })
        }
    };
    emit(Event::Playing {
        player: run.player.clone(),
        url: url.to_string(),
        note: note.clone(),
        ipc: run.ipc.clone(),
        embedded: req.wid.is_some(),
    });
    let mut subs = subs.to_vec();
    let ortak_subs = Arc::new(std::sync::Mutex::new(subs.clone()));
    let mut hint: Option<crate::subs::VideoHint> = None;
    let mut gelen: Option<GecAltyazi> = None;
    let esitleme_dur = Arc::new(AtomicBool::new(false));

    let oda_dur = Arc::new(AtomicBool::new(false));
    let oda_is = match (&opts.oda, &run.ipc) {
        (Some(oda), Some(ipc)) => {
            let o = Oynatma {
                ipc: ipc.clone(),
                baslik: title.to_string(),
                url: url.to_string(),
                ses: opts.ses.clone(),
                dis: opts.dis.clone(),
                canli: opts.canli,
                altyazilar: ortak_subs.clone(),
                medya_no: opts.medya_no,
            };
            let (oda, dur) = (oda.clone(), oda_dur.clone());
            Some(std::thread::spawn(move || birlikte::esle(&oda, &o, &dur)))
        }
        (Some(_), None) => {
            emit(Event::Status("Birlikte izleme yalnız mpv oynatıcıyla çalışır".into()));
            None
        }
        _ => None,
    };

    let (mut pos, mut dur) = (None, None);
    let mut fs = false;
    let mut tick: u32 = 0;
    // dizi: bölüm listesi oynatıcıya verildi mi, son konuşma anı, seçilen bölüm
    let mut bolum_verildi = false;
    let mut son_k: Option<f64> = None;
    let mut next: Option<Target> = None;
    let mut sonraki_istendi = false;
    let basladi = Instant::now();
    // elle altyazı kaydırması: (bayrak, sub-delay, seçili harici altyazı dosyası)
    let mut el_kayma: Option<(f64, String)> = None;
    // oynatırken değiştirilen altyazı görünümü: (sub-scale, sub-pos)
    let mut gorunum: Option<(f64, f64)> = None;
    let (mut ses_bakildi, mut yanlis_ses) = (false, false);
    let mut ai_istendi = false;
    // odada herkes aynı adresi oynatır: çözünürlük orada değiştirilmez
    let mut goruntu = opts
        .kopya
        .clone()
        .filter(|_| opts.oda.is_none() && !crate::backend::token().is_empty())
        .map(|k| crate::goruntu::Goruntu::yeni(url, k));
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = run.child.kill();
        }
        match run.child.try_wait() {
            Ok(Some(_)) | Err(_) => break,
            Ok(None) => {}
        }
        if let Some(ipc) = &run.ipc {
            if let Some(rx) = &gec {
                match rx.try_recv() {
                    Ok(g) => {
                        gelen = Some(g);
                        gec = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => gec = None,
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
            }
            // video açılmadan altyazı eklenemez, ses izleri bilinmez
            let acildi = (gelen.is_some() || !ses_bakildi) && crate::player::query(ipc, &["duration"]).is_some_and(|v| v[0].is_some());
            if let (true, false, Some(d)) = (acildi, ses_bakildi, opts.ses_dili.as_deref()) {
                if !crate::player::ses_var(d, &ses_izleri(ipc)) {
                    if opts.ses_sart {
                        yanlis_ses = true;
                        let _ = run.child.kill();
                        let _ = run.child.wait();
                        break;
                    }
                    if !dublaj {
                        crate::player::command(ipc, serde_json::json!(["show-text", "Yapımın kendi dilinde kopya bulunamadı", 5000]));
                    }
                }
            }
            if acildi && !ses_bakildi {
                crate::hazirlik::kayit(&format!("oynatıcı videoyu açtı: {} ms", basladi.elapsed().as_millis()));
            }
            ses_bakildi |= acildi;
            if let Some(g) = goruntu.as_mut().filter(|_| ses_bakildi) {
                g.adim(ipc, pos, dur);
            }
            if let Some(g) = gelen.take_if(|_| acildi) {
                let bas = pos.or(opts.start).unwrap_or(0.0);
                note = g.note;
                subs = g.subs;
                let turkce_ses = dublaj && dublaj_caliyor(ipc);
                altyazi_ekle(ipc, cfg, &subs, !turkce_ses);
                if dublaj && !turkce_ses {
                    crate::player::command(ipc, serde_json::json!(["show-text", "Bu kopyada Türkçe ses yok, orijinal ses çalıyor", 5000]));
                }
                if let Ok(mut o) = ortak_subs.lock() {
                    *o = subs.clone();
                }
                // önce eşitleme: dosyaların sunucudan gelen hâlini okumalı
                if g.oturdu {
                    // zamanlar kesin: oynatıcının kendi ses eşitlemesi de karışmasın
                    for p in &subs {
                        crate::player::command(ipc, serde_json::json!(["script-message", "torbank-autosync", "sunucu", p.display().to_string()]));
                    }
                } else if !subs.is_empty() && !crate::backend::token().is_empty() {
                    start_sub_sync(ipc.clone(), url.to_string(), &g.hint, subs.clone(), opts.start.unwrap_or(0.0), esitleme_dur.clone());
                }
                let turkce_var = !turkceler(&subs).is_empty() || gomulu_turkce(ipc);
                if auto_ai && !turkce_ses && !turkce_var && !subs.is_empty() {
                    ai_istendi = true;
                    start_ai_translation(cfg.backend(), ipc.clone(), subs.clone(), title.to_string(), bas, true);
                } else if !turkce_var && cfg.sub_auto && !turkce_ses && !note.is_empty() {
                    crate::player::command(ipc, serde_json::json!(["show-text", note, 3000]));
                }
                // videoya oturtulan dosyada elle kaydırma sunucudaki ham dosyaya göre değildir: bildirilmez
                hint = (!g.oturdu).then_some(g.hint);
            }
            if let (Some(b), Some(cur), false) = (&opts.bolumler, opts.bolum, bolum_verildi) {
                let hazir = b.lock().ok().and_then(|g| g.clone());
                if let Some(list) = hazir.filter(|l| l.len() > 1) {
                    bolum_verildi = crate::player::command(
                        ipc,
                        serde_json::json!(["set_property", "user-data/torbank/bolumler", bolum_json(&list, cur)]),
                    );
                }
            }
            // altyazılar oynarken eşitlenip yeniden yazılabilir: arada bir yeniden hesapla
            if opts.bolum.is_some() && tick % 40 == 4 {
                let s = subs
                    .iter()
                    .filter_map(|p| std::fs::read_to_string(p).ok())
                    .filter_map(|t| son_konusma(&t))
                    .fold(None, |a: Option<f64>, b| Some(a.map_or(b, |x| x.max(b))));
                if s.is_some() && s != son_k
                    && crate::player::command(ipc, serde_json::json!(["set_property", "user-data/torbank/son_konusma", s]))
                {
                    son_k = s;
                }
            }
            let want_pos = tick % 6 == 0;
            let props: &[&str] = if want_pos {
                &["user-data/torbank/fs", "user-data/torbank/ai", "user-data/torbank/sonraki", "time-pos", "duration"]
            } else {
                &["user-data/torbank/fs", "user-data/torbank/ai", "user-data/torbank/sonraki"]
            };
            if let Some(v) = crate::player::query(ipc, props) {
                // oynatıcıda başka bölüm seçildi (ya da jenerikte sayaç bitti): kapat, uygulama açar
                if let (Some(x), None, Some(b)) = (v[2].filter(|x| *x > 0.5), &next, &opts.bolumler) {
                    let (s, e) = ((x / 10000.0) as u32, (x as u32) % 10000);
                    let hedef = b.lock().ok().and_then(|g| {
                        g.as_ref()?.iter().find(|ep| ep.season == s && ep.episode == e).map(|ep| ep.target.clone())
                    });
                    crate::player::command(ipc, serde_json::json!(["set_property", "user-data/torbank/sonraki", 0]));
                    if hedef.is_some() {
                        next = hedef;
                        crate::player::command(ipc, serde_json::json!(["quit"]));
                    }
                }
                // altyazılar hâlâ iniyorsa istek onlar gelince işlenir
                if v[1].map(|x| x > 0.5).unwrap_or(false) && gec.is_none() && gelen.is_none() {
                    crate::player::command(ipc, serde_json::json!(["set_property", "user-data/torbank/ai", 0]));
                    // 2: hiçbir Türkçe altyazı bu videoya uymadı (start_sub_sync)
                    let kendiliginden = v[1] == Some(2.0);
                    if kendiliginden && (ai_istendi || !auto_ai) {
                        continue;
                    }
                    ai_istendi = true;
                    start_ai_translation(cfg.backend(), ipc.clone(), subs.to_vec(), title.to_string(), pos.unwrap_or(0.0), false);
                }
                let now_fs = v[0].map(|x| x > 0.5).unwrap_or(false);
                if now_fs != fs {
                    fs = now_fs;
                    emit(Event::Fullscreen(fs));
                }
                if want_pos {
                    let k = crate::player::query_values(
                        ipc,
                        &[
                            "user-data/torbank/el_kayma",
                            "sub-delay",
                            "current-tracks/sub/external-filename",
                            "user-data/torbank/gorunum",
                            "sub-scale",
                            "sub-pos",
                        ],
                    );
                    if let Some(k) = k {
                        let el = k[0].as_ref().and_then(|x| x.as_f64()).unwrap_or(0.0) > 0.5;
                        let d = k[1].as_ref().and_then(|x| x.as_f64());
                        let f = k[2].as_ref().and_then(|x| x.as_str()).map(String::from);
                        if let (true, Some(d), Some(f)) = (el, d, f) {
                            el_kayma = Some((d, f));
                        }
                        let g = k[3].as_ref().and_then(|x| x.as_f64()).unwrap_or(0.0) > 0.5;
                        if let (true, Some(sc), Some(sp)) =
                            (g, k[4].as_ref().and_then(|x| x.as_f64()), k[5].as_ref().and_then(|x| x.as_f64()))
                        {
                            gorunum = Some((sc, sp));
                        }
                    }
                    if let Some(p) = v[3].filter(|p| goruntu.as_mut().is_none_or(|g| g.konum_gecerli(*p))) {
                        pos = Some(p);
                    }
                    if let Some(d) = v[4] {
                        dur = Some(d);
                    }
                    if let (Some(p), Some(d)) = (pos, dur) {
                        if d - p < 240.0 && p > d * 0.5 {
                            if let (Some(is), Some(t)) = (&opts.sonraki, siradaki(&opts)) {
                                if !std::mem::replace(&mut sonraki_istendi, true) {
                                    let is = is.clone();
                                    std::thread::spawn(move || is(t));
                                }
                            }
                        }
                        emit(Event::Progress(p, d));
                    }
                }
            }
        }
        tick = tick.wrapping_add(1);
        std::thread::sleep(Duration::from_millis(250));
    }
    if let Some(g) = &mut goruntu {
        g.kapat();
    }
    esitleme_dur.store(true, Ordering::Relaxed);
    oda_dur.store(true, Ordering::Relaxed);
    if let (Some(is), Some(oda)) = (oda_is, opts.oda.clone()) {
        // misafirler beklemeye geçsin; uygulama bunun için beklemesin
        std::thread::spawn(move || {
            let _ = is.join();
            birlikte::ara_ver(&oda);
        });
    }
    if fs {
        emit(Event::Fullscreen(false));
    }
    if let Some((sc, sp)) = gorunum {
        emit(Event::SubLook(sc as f32, (100.0 - sp).clamp(0.0, crate::config::SUB_POS_MAX as f64) as u8));
    }
    if let (Some((delay, file)), Some(hint)) = (el_kayma, &hint) {
        report_sub_delay(hint, &file, delay);
    }
    Ok(Outcome {
        url: url.to_string(),
        player: Some(run.player),
        note,
        position: pos,
        duration: dur,
        filename,
        next,
        yanlis_ses,
    })
}

/// Elle yapılan altyazı kaydırmasını sunucuya bildirir (arka planda). Altyazı
/// kimliği sunucunun dosya adına eklediği 16 hanelik özettir.
fn report_sub_delay(hint: &crate::subs::VideoHint, file: &str, delay: f64) {
    let ad = std::path::Path::new(file).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let Some(sub) = ad.strip_suffix(".srt").and_then(|k| k.rsplit('.').next()).filter(|k| k.len() == 16 && k.chars().all(|c| c.is_ascii_hexdigit())).map(String::from) else {
        return;
    };
    let video = match (&hint.hash, &hint.filename) {
        (Some(h), _) => format!("h:{}", h.to_lowercase()),
        (None, Some(f)) => format!("f:{}", f.to_lowercase().chars().take(200).collect::<String>()),
        _ => return,
    };
    if delay.abs() < 0.1 || delay.abs() > 600.0 {
        return;
    }
    std::thread::spawn(move || {
        let _ = crate::backend::altyazi_kayma(&video, &sub, delay);
    });
}

/// Sunucunun video kimliği (h:<moviehash> ya da f:<dosya adı>)
fn video_key(hint: &crate::subs::VideoHint) -> Option<String> {
    match (&hint.hash, &hint.filename) {
        (Some(h), _) => Some(format!("h:{}", h.to_lowercase())),
        (None, Some(f)) => Some(format!("f:{}", f.to_lowercase().chars().take(200).collect::<String>())),
        _ => None,
    }
}

/// Dosya adının sonundaki 16 haneli altyazı kimliği (sunucu ekler)
fn sub_id(path: &std::path::Path) -> Option<String> {
    let ad = path.file_name()?.to_string_lossy().to_lowercase();
    ad.strip_suffix(".srt")
        .and_then(|k| k.rsplit('.').next())
        .filter(|k| k.len() == 16 && k.chars().all(|c| c.is_ascii_hexdigit()))
        .map(String::from)
}

/// Altyazı dosya adındaki dil ("….tur.0.<kimlik>.srt", "Film.tur.srt" → "tur")
pub fn sub_lang(path: &std::path::Path) -> String {
    let ad = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let sayi = |p: &&str| p.chars().all(|c| c.is_ascii_digit()) || (p.len() == 16 && p.chars().all(|c| c.is_ascii_hexdigit()));
    ad.split('.').rev().skip(1).find(|p| !sayi(p)).unwrap_or_default().to_string()
}

/// Yapay zekâ çevirisinin dosyası: İngilizcesinin yanında durur
fn ceviri_yolu(kaynak: &std::path::Path) -> std::path::PathBuf {
    kaynak.with_extension("tr-ai.srt")
}

/// Çeviri dosyasını çeviri de eşitleme de yazar; ikisi aynı anda yazmasın.
static CEVIRI_KILIT: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// mpv'deki harici altyazı izleri: (iz no, dosya adı)
fn harici_izler(ipc: &str) -> Vec<(i64, String)> {
    crate::player::query_values(ipc, &["track-list"])
        .and_then(|mut x| x.remove(0))
        .and_then(|l| l.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter(|t| t.get("type").and_then(|x| x.as_str()) == Some("sub"))
        .filter_map(|t| {
            let ext = t.get("external-filename").and_then(|x| x.as_str())?;
            let ad = std::path::Path::new(ext).file_name()?.to_string_lossy().to_string();
            Some((t.get("id").and_then(|x| x.as_i64())?, ad))
        })
        .collect()
}

fn iz_bul(izler: &[(i64, String)], p: &std::path::Path) -> Option<i64> {
    let ad = p.file_name()?.to_string_lossy().to_string();
    izler.iter().find(|(_, a)| *a == ad).map(|(i, _)| *i)
}

/// Sunucu videonun sesini arka planda baştan sona dinleyip altyazıları parça parça
/// (reklam arası/kesim farkları dahil) oturtur. Sonuç geldikçe dosya yenilenir ve
/// mpv'de yeniden yüklenir; seçili altyazı bu videoya ait değilse aynı dilde
/// uyan başka altyazıya geçilir. Elle kaydırılmış altyazıya dokunulmaz.
///
/// Sunucu çalışırken mpv içindeki yerel eşitleme (torbank-sync.lua) bu altyazılara
/// karışmaz: ikisi birden düzeltirse doğru altyazı ikinci kez kayar. Sunucuya
/// ulaşılamazsa iş yerel eşitlemeye kalır.
fn start_sub_sync(
    ipc: String,
    stream: String,
    hint: &crate::subs::VideoHint,
    subs: Vec<std::path::PathBuf>,
    start: f64,
    stop: Arc<AtomicBool>,
) {
    let Some(video) = video_key(hint) else { return };
    // sunucunun verdiği metinler (kimlik bunlara göre)
    let ilk: Vec<(std::path::PathBuf, String, String)> = subs
        .iter()
        .filter(|p| !p.to_string_lossy().contains("tr-ai"))
        .filter_map(|p| Some((p.clone(), sub_id(p)?, std::fs::read_to_string(p).ok()?)))
        .collect();
    if ilk.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let cmd = |v: serde_json::Value| crate::player::command(&ipc, v);
        // yerel eşitlemeye: bu dosyalar için "bekle" / "birak" / "sunucu"
        let yerel = |ne: &str| {
            for (p, _, _) in &ilk {
                for p in [p.clone(), ceviri_yolu(p)] {
                    cmd(serde_json::json!(["script-message", "torbank-autosync", ne, p.display().to_string()]));
                }
            }
        };
        let gonder: Vec<(String, String)> = ilk.iter().map(|(_, k, t)| (k.clone(), t.clone())).collect();
        // başlangıç yeri oturana kadar yalnız her dilin ilk altyazısı sorulur (küçük istek, çabuk yanıt)
        let mut diller = std::collections::HashSet::new();
        let az: Vec<(String, String)> =
            ilk.iter().filter(|(p, _, _)| diller.insert(sub_lang(p))).map(|(_, k, t)| (k.clone(), t.clone())).collect();
        // dosyada şu an olan metin
        let mut simdiki: std::collections::HashMap<String, String> = ilk.iter().map(|(_, k, t)| (k.clone(), t.clone())).collect();
        let mut uymuyor: std::collections::HashSet<std::path::PathBuf> = std::collections::HashSet::new();
        let mut hata = 0;
        let mut ceviri_istendi = false;
        let basladi = Instant::now();
        let mut hazir = false;
        let mut bekle = Duration::from_millis(500);
        loop {
            let t0 = Instant::now();
            while t0.elapsed() < bekle {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            if hata == 0 {
                yerel("bekle");
            }
            let konum = crate::player::query(&ipc, &["time-pos"]).and_then(|x| x[0]);
            let hepsi = hazir || az.len() == gonder.len();
            let v = match crate::backend::altyazi_esitle(&stream, &video, start, konum, if hepsi { &gonder } else { &az }) {
                Ok(v) => v,
                Err(_) => {
                    hata += 1;
                    if hata == 3 {
                        yerel("birak");
                    }
                    if hata >= 8 {
                        return;
                    }
                    bekle = Duration::from_secs(if hata < 3 { 5 } else { 20 });
                    continue;
                }
            };
            if stop.load(Ordering::Relaxed) {
                return;
            }
            hata = 0;
            let izler = harici_izler(&ipc);
            let sid = crate::player::query(&ipc, &["sid"]).and_then(|x| x[0]).map(|x| x as i64);
            let elle = crate::player::query(&ipc, &["user-data/torbank/el_kayma"]).and_then(|x| x[0]).unwrap_or(0.0) > 0.5;
            for s in v.get("sonuclar").and_then(|x| x.as_array()).into_iter().flatten() {
                let Some(k) = s.get("sub").and_then(|x| x.as_str()) else { continue };
                let Some((path, _, _)) = ilk.iter().find(|(_, kk, _)| kk == k) else { continue };
                if s.get("uymuyor").and_then(|x| x.as_bool()) == Some(true) {
                    uymuyor.insert(path.clone());
                    continue;
                }
                uymuyor.remove(path);
                let Some(yeni) = s.get("srt").and_then(|x| x.as_str()) else { continue };
                if simdiki.get(k).map(|t| t == yeni).unwrap_or(false) {
                    continue;
                }
                let id = iz_bul(&izler, path);
                let ceviri = ceviri_yolu(path);
                let ceviri_id = iz_bul(&izler, &ceviri);
                if elle && sid.is_some() && (id == sid || ceviri_id == sid) {
                    continue; // kullanıcı bu altyazıyı elle ayarladı
                }
                let kilit = CEVIRI_KILIT.lock();
                if std::fs::write(path, yeni.as_bytes()).is_err() {
                    continue;
                }
                simdiki.insert(k.to_string(), yeni.to_string());
                // bu altyazıdan yapılan çeviri de aynı zamanlamayı alır
                let cevrildi = ceviri_id.is_some()
                    && std::fs::read_to_string(&ceviri)
                        .ok()
                        .and_then(|c| crate::subs::zamani_aktar(yeni, &c))
                        .is_some_and(|c| std::fs::write(&ceviri, c.as_bytes()).is_ok());
                drop(kilit);
                for (id, p) in [(id, path), (ceviri_id.filter(|_| cevrildi), &ceviri)] {
                    if let Some(id) = id {
                        crate::player::altyazi_yenile(&ipc, id);
                        cmd(serde_json::json!(["script-message", "torbank-autosync", "sunucu", p.display().to_string()]));
                    }
                }
            }
            // seçili altyazı bu videoya ait değilse aynı dilde uyan başkasına geç
            let secili = ilk.iter().map(|(p, _, _)| p).find(|p| sid.is_some() && iz_bul(&izler, p) == sid);
            if let Some(sec) = secili.filter(|p| uymuyor.contains(*p)) {
                let dil = sub_lang(sec);
                let yerine = ilk
                    .iter()
                    .map(|(p, _, _)| p)
                    .find(|p| *p != sec && sub_lang(p) == dil && !uymuyor.contains(*p))
                    .and_then(|p| iz_bul(&izler, p));
                if let Some(id) = yerine {
                    cmd(serde_json::json!(["set_property", "sid", id]));
                    cmd(serde_json::json!(["show-text", "Altyazı bu videoya uymuyordu, başka altyazı açıldı", 4000]));
                } else if !ceviri_istendi {
                    ceviri_istendi = true;
                    cmd(serde_json::json!(["set_property", "user-data/torbank/ai", 2]));
                }
            }
            match v.get("durum").and_then(|x| x.as_str()) {
                Some("dinleniyor") => {}
                Some("tamam") if hepsi => return yerel("sunucu"),
                Some("tamam") => {}
                // sunucu sesi okuyamadı
                _ => return yerel("birak"),
            }
            let once = hazir;
            hazir = hazir || v.get("hazir").and_then(|x| x.as_bool()).unwrap_or(true) || basladi.elapsed() > Duration::from_secs(30);
            bekle = match (hazir, once) {
                (false, _) => Duration::from_millis(1500),
                (true, false) => Duration::from_millis(500), // yedek altyazılar hemen sorulsun
                _ if basladi.elapsed() < Duration::from_secs(60) => Duration::from_secs(4),
                _ => Duration::from_secs(12),
            };
        }
    });
}

/// "Türkçe (AI)": indirilen İngilizce altyazıyı sunucuda parça parça çevirip
/// oynatıcıya ekler. Hep izlenen yerin çevresi önce çevrilir, dosya ilerledikçe yenilenir.
fn start_ai_translation(backend: String, ipc: String, subs: Vec<std::path::PathBuf>, title: String, from: f64, auto: bool) {
    std::thread::spawn(move || {
        // Oynatıcının IPC'si hazır olana kadar bekle
        for _ in 0..60 {
            if crate::player::query(&ipc, &["pid"]).is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        let cmd = |v: serde_json::Value| crate::player::command(&ipc, v);
        let state = |s: &str| {
            cmd(serde_json::json!(["set_property", "user-data/torbank/ai_state", s]));
        };
        // Saate göre en iyi eşleşen (hash ile gelen) İngilizce altyazı listede önce gelir
        let src = subs.iter().find(|p| {
            let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            (n.contains(".eng.") || n.contains(".en.")) && !n.contains("tr-ai")
        });
        let Some(src) = src else {
            if !auto {
                state("error:İngilizce altyazı yok");
            }
            return;
        };
        let Ok(text) = std::fs::read_to_string(src) else {
            state("error:dosya okunamadı");
            return;
        };
        state("working");
        cmd(serde_json::json!(["show-text", "Türkçe altyazı hazırlanıyor…", 4000]));
        let out = ceviri_yolu(src);
        let path = out.display().to_string();
        let track: std::sync::Mutex<Option<i64>> = std::sync::Mutex::new(None);
        // Bu dosyadan eklenmiş altyazı izinin kimliği (sub-add'in bitmesini bekleyerek)
        let find_id = |not: Option<i64>| -> Option<i64> {
            for _ in 0..30 {
                let list = crate::player::query_values(&ipc, &["track-list"]).and_then(|mut v| v.remove(0));
                let id = list.as_ref().and_then(|l| l.as_array()).and_then(|a| {
                    a.iter().find_map(|t| {
                        let ext = t.get("external-filename").and_then(|x| x.as_str())?;
                        let id = t.get("id").and_then(|x| x.as_i64())?;
                        (t.get("type").and_then(|x| x.as_str()) == Some("sub") && ext == path && Some(id) != not).then_some(id)
                    })
                });
                if id.is_some() {
                    return id;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            None
        };
        // kullanıcı sarınca çeviri de oraya geçsin
        let son_konum = std::sync::Mutex::new(from);
        let konum = || {
            let k = crate::player::query(&ipc, &["time-pos"]).and_then(|v| v[0]);
            let mut s = son_konum.lock().unwrap();
            // açılırken başa yakın görünebilir: kalınan yere gidilene kadar o sayılır
            if let Some(k) = k.filter(|k| *k > 1.0) {
                *s = k;
            }
            *s
        };
        let res = crate::subs::translate_progressive(&backend, &text, &title, konum, |srt, _| {
            {
                // İngilizcesi bu arada sese oturtulduysa çeviri de onun zamanlamasını alır
                let _kilit = CEVIRI_KILIT.lock();
                let srt = std::fs::read_to_string(src).ok().and_then(|k| crate::subs::zamani_aktar(&k, &srt)).unwrap_or(srt);
                if std::fs::write(&out, srt.as_bytes()).is_err() {
                    return;
                }
            }
            let mut t = track.lock().unwrap();
            // çözünürlük değişince izler yeniden numaralanır: eski numara başka altyazının olabilir
            if let Some(eski) = *t {
                let ad = out.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let izler = harici_izler(&ipc);
                if !izler.iter().any(|(i, a)| *i == eski && *a == ad) {
                    *t = iz_bul(&izler, &out);
                }
            }
            match *t {
                None => {
                    cmd(serde_json::json!(["sub-add", path, "select", "Türkçe (AI)", "tr"]));
                }
                Some(old) => {
                    // Önce yenisini ekle, sonra eskisini kaldır (altyazı bir an bile kaybolmasın)
                    let sid = crate::player::query(&ipc, &["sid"]).and_then(|v| v[0]).map(|x| x as i64);
                    let flag = if sid == Some(old) { "select" } else { "auto" };
                    cmd(serde_json::json!(["sub-add", path, flag, "Türkçe (AI)", "tr"]));
                    if let Some(new) = find_id(Some(old)) {
                        cmd(serde_json::json!(["sub-remove", old]));
                        *t = Some(new);
                        return;
                    }
                }
            }
            let old = *t;
            *t = find_id(old).or(old);
        });
        match res {
            Ok(()) => state(""),
            Err(e) => {
                let short: String = e.chars().take(40).collect();
                state(&format!("error:{short}"));
            }
        }
    });
}

/// YouTube'daki resmi yayını oynat (Türk yapımları, maç kayıtları, canlı yayınlar).
pub fn play_youtube(
    cfg: &Config,
    id: &str,
    title: &str,
    mut opts: PlayOptions,
    cancel: Arc<AtomicBool>,
    emit: impl Fn(Event),
) -> Result<Outcome, String> {
    emit(Event::Status("YouTube hazırlanıyor…".into()));
    // yt-dlp sunucuda çalışır; görüntü ve ses sunucudan akar
    let y = crate::backend::youtube_prepare(id)?;
    if cancel.load(Ordering::Relaxed) {
        return Err("İptal edildi".into());
    }
    let mut extra = vec!["--ytdl=no".to_string(), "--alang=tr,tur".to_string()];
    if let Some(a) = &y.ses {
        extra.push(format!("--audio-files-append={a}"));
    }
    opts.ses = y.ses;
    opts.canli = y.canli;
    run_player(cfg, &y.video, title, &[], opts, cancel, &emit, "YouTube".into(), None, extra, false, None)
}

/// Resmi kanalın herkese açık canlı yayınını oynat (TRT).
pub fn play_canli(cfg: &Config, url: &str, title: &str, opts: PlayOptions, cancel: Arc<AtomicBool>, emit: impl Fn(Event)) -> Result<Outcome, String> {
    let opts = PlayOptions { canli: true, start: None, ..opts };
    run_player(cfg, url, title, &[], opts, cancel, &emit, "Canlı yayın".into(), None, vec!["--ytdl=no".into()], false, None)
}

/// Davetle izleme: odada ne oynarsa onu ortak zamandan açar. Video bitince ya da
/// değişince sıradakini bekler; kullanıcı oynatıcıyı kapatınca odadan çıkar.
pub fn misafir(cfg: &Config, oda: &Arc<Oda>, wid: Option<i64>, cancel: Arc<AtomicBool>, emit: impl Fn(Event)) -> Result<Outcome, String> {
    let mut izlenen = -1;
    let mut bekliyor = false;
    let mut yazan = String::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Birlikte izlemeden çıkıldı".into());
        }
        if oda.bitti() {
            return Err("Birlikte izleme bitti".into());
        }
        let d = oda.durum().ok_or("Davet okunamadı")?;
        let Some(m) = d.medya.clone().filter(|_| d.medya_no != izlenen) else {
            // sıradaki film belli olunca kart onun adını taşır
            let (baslik, yazi) = match &d.sirada {
                Some(f) => (f.clone(), format!("{} başlatınca burada açılacak", d.sahip)),
                None => ("Birlikte izle".to_string(), format!("{} film seçiyor, açınca burada başlayacak", d.sahip)),
            };
            if !bekliyor || yazan != format!("{baslik}{yazi}") {
                bekliyor = true;
                yazan = format!("{baslik}{yazi}");
                emit(Event::Baslik(baslik));
                emit(Event::Bekle(yazi));
            }
            std::thread::sleep(Duration::from_millis(250));
            continue;
        };
        // buradayken yeni bir şey açıldıysa herkes bu oynatıcıyı bekler; süren filme
        // sonradan katılan kimseyi durdurmaz
        if (bekliyor || izlenen >= 0) && !m.canli {
            oda.yukleniyor(d.medya_no);
        }
        bekliyor = false;
        izlenen = d.medya_no;
        emit(Event::Baslik(d.baslik.clone()));
        let mut extra = vec!["--ytdl=no".to_string()];
        match (&m.ses, &m.dis) {
            (_, Some(d)) => extra.extend(d.mpv()),
            (Some(a), _) => extra.push(format!("--audio-files-append={}", crate::backend::abs_url(a))),
            _ if !m.canli => extra.push(format!("--aid={}", m.ses_iz + 1)),
            _ => {}
        }
        if !m.canli {
            extra.push(format!("--start={:.2}", d.simdi()));
        }
        if !d.oynuyor {
            extra.push("--pause".into());
        }
        let opts = PlayOptions { wid, oda: Some(oda.clone()), canli: m.canli, medya_no: Some(d.medya_no), ..Default::default() };
        let url = crate::backend::abs_url(&m.url);
        let o = run_player(cfg, &url, &d.baslik, &[], opts, cancel.clone(), &emit, format!("{} ile birlikte", d.sahip), None, extra, false, None)?;
        // video hâlâ oynarken kapatan kullanıcıdır; sona gelindiyse sıradaki beklenir
        let ayni = oda.durum().is_some_and(|x| x.medya_no == izlenen && x.medya.is_some());
        let sonda = o.position.zip(o.duration).is_some_and(|(p, d)| p > d - 15.0);
        if o.player.is_none() || (ayni && !sonda) {
            return Ok(o);
        }
    }
}

/// Kütüphaneden doğrudan bir dosyayı oynat.
pub fn play_file(
    tb: &TorBox,
    cfg: &Config,
    torrent_id: i64,
    file: &TbFile,
    opts: PlayOptions,
    cancel: Arc<AtomicBool>,
    emit: impl Fn(Event),
) -> Result<Outcome, String> {
    emit(Event::Status("Akış linki alınıyor…".into()));
    let url = tb.stream_link(torrent_id, file.id)?;
    let name = base_name(file);
    run_player(cfg, &url, &name, &[], opts, cancel, &emit, String::new(), Some(name.clone()), vec![], false, None)
}

/// TorBox hazırlarken durum sorulur; kısa bir kopukluk bekleyen filmi düşürmesin diye yeniden denenir.
fn durum_sor(tb: &TorBox, id: i64, cancel: &AtomicBool) -> Result<crate::torbox::TbTorrent, String> {
    let mut kalan = 5;
    loop {
        match tb.torrent(id) {
            Err(_) if kalan > 0 && !cancel.load(Ordering::Relaxed) => {
                kalan -= 1;
                std::thread::sleep(Duration::from_secs(3));
            }
            r => return r,
        }
    }
}

/// İndirme için: kaynağı TorBox'a ekler, hazır olmasını bekler ve dosyanın
/// doğrudan linkini döndürür (link, dosya adı, boyut).
pub fn resolve_link(
    tb: &TorBox,
    target: &Target,
    source: &Source,
    cancel: &AtomicBool,
    status: impl Fn(String),
) -> Result<(String, String, u64), String> {
    status("TorBox'a ekleniyor…".into());
    let id = tb.add_magnet(&source.magnet(), &source.hash)?;
    let start = Instant::now();
    let torrent = loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("İptal edildi".into());
        }
        let t = durum_sor(tb, id, cancel)?;
        if t.ready() && !t.files.is_empty() {
            break t;
        }
        let pct = if t.progress <= 1.0 { t.progress * 100.0 } else { t.progress };
        status(format!("TorBox hazırlıyor · %{pct:.0}"));
        if start.elapsed() > Duration::from_secs(60 * 60) {
            return Err("TorBox 1 saatte hazırlayamadı".into());
        }
        std::thread::sleep(Duration::from_secs(3));
    };
    let file = pick_file(&torrent.files, target, source.filename.as_deref()).ok_or("Torrentte video dosyası yok")?;
    let url = tb.stream_link(id, file.id)?;
    Ok((url, base_name(file), file.size))
}

/// İndirilmiş (yerel) bir dosyayı oynat.
pub fn play_local(
    cfg: &Config,
    path: &std::path::Path,
    title: &str,
    subs: &[std::path::PathBuf],
    opts: PlayOptions,
    cancel: Arc<AtomicBool>,
    emit: impl Fn(Event),
) -> Result<Outcome, String> {
    let url = path.to_string_lossy().to_string();
    let name = path.file_name().map(|n| n.to_string_lossy().to_string());
    // izlerken gelen altyazılarla aynı yol: yalnız Türkçe açılır (dublajda kapalı başlar),
    // yanında yalnız İngilizcesi varsa çevrilir
    let (gonder, gelen) = std::sync::mpsc::channel();
    let _ = gonder.send(GecAltyazi { hint: Default::default(), subs: subs.to_vec(), note: String::new(), oturdu: false });
    let yabanci = opts.ses_dili.as_deref().is_some_and(|d| d != "tr");
    let auto_ai = yabanci && cfg.sub_auto && cfg.ai_subs && !crate::backend::token().is_empty();
    run_player(cfg, &url, title, &[], opts, cancel, &emit, String::new(), name, vec![], auto_ai, Some(gelen))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yalniz_turkce_altyazi_secilir() {
        let l: Vec<std::path::PathBuf> =
            ["a.b.tur.0.0123456789abcdef.srt", "a.eng.0.srt", "Film.tur.srt", "a.eng.0.0123456789abcdef.tr-ai.srt"].iter().map(Into::into).collect();
        assert_eq!(l.iter().map(|p| sub_lang(p)).collect::<Vec<_>>(), ["tur", "eng", "tur", "tr-ai"]);
        assert_eq!(turkceler(&l).len(), 2);
    }

    fn f(id: i64, name: &str, size: u64) -> TbFile {
        TbFile { id, name: name.into(), short_name: name.into(), size, mimetype: None }
    }

    #[test]
    fn son_konusma_reklami_saymaz() {
        let srt = "1\n00:00:01,000 --> 00:00:02,500\nMerhaba\n\n2\n00:41:10,200 --> 00:41:12,750\nSon söz.\n\n3\n00:43:00,000 --> 00:43:04,000\nSubtitles by OpenSubtitles.org\n";
        assert_eq!(son_konusma(srt), Some(41.0 * 60.0 + 12.75));
        assert_eq!(son_konusma(&srt.replace('\n', "\r\n")), Some(41.0 * 60.0 + 12.75));
        assert_eq!(son_konusma(""), None);
    }

    #[test]
    fn bolum_listesi_sirali() {
        let ep = |s: u32, e: u32| crate::catalog::Episode {
            season: s,
            episode: e,
            title: format!("B{e}"),
            thumbnail: None,
            yayin: None,
            overview: None,
            target: Target::default(),
        };
        let j = bolum_json(&[ep(2, 1), ep(0, 1), ep(1, 2), ep(1, 1)], (1, 2));
        assert_eq!(j, r#"{"cur":[1,2],"list":[[1,1,"B1"],[1,2,"B2"],[2,1,"B1"]]}"#);
    }

    #[test]
    fn picks_episode() {
        let files = vec![
            f(0, "Show.S01E01.1080p.mkv", 900),
            f(1, "Show.S01E02.1080p.mkv", 800),
            f(2, "Show.S01E10.1080p.mkv", 950),
            f(3, "sample.mkv", 10),
        ];
        let t = Target { season: Some(1), episode: Some(2), ..Default::default() };
        assert_eq!(pick_file(&files, &t, None).unwrap().id, 1);
        let t = Target { season: Some(1), episode: Some(1), ..Default::default() };
        assert_eq!(pick_file(&files, &t, None).unwrap().id, 0);
    }

    #[test]
    fn picks_largest_for_movie() {
        let files = vec![f(0, "Movie.mkv", 50_000), f(1, "Movie.srt", 10), f(2, "Extras.mkv", 900)];
        assert_eq!(pick_file(&files, &Target::default(), None).unwrap().id, 0);
    }

    #[test]
    fn anime_batch_uses_absolute_number() {
        let files = vec![
            f(0, "One Piece/[AT] One Piece - 0007 [1080p].mkv", 500),
            f(1, "One Piece/[AT] One Piece - 0054 [1080p].mkv", 400),
        ];
        // Kitsu 54. bölüm = IMDb S04E07
        let t = Target { season: Some(4), episode: Some(7), kitsu: Some(("12".into(), 54)), ..Default::default() };
        assert_eq!(pick_file(&files, &t, None).unwrap().id, 1);
    }

    #[test]
    fn picks_anime_episode() {
        let files = vec![
            f(0, "[Group] Anime - 04 [1080p].mkv", 500),
            f(1, "[Group] Anime - 05 [1080p].mkv", 400),
        ];
        let t = Target { season: Some(1), episode: Some(5), kitsu: Some(("1".into(), 5)), ..Default::default() };
        assert_eq!(pick_file(&files, &t, None).unwrap().id, 1);
    }
}

#[cfg(test)]
mod gec_altyazi_tests {
    use super::*;

    /// Elle çalıştırılır: mpv ve ekran gerekir. TORBANK_TEST_VIDEO=<video> TORBANK_TEST_SUB=<srt>
    /// Altyazı 4 sn sonra "iner": oynatıcı o arada açılmış olmalı, sonra altyazı eklenip seçilmeli.
    #[test]
    #[ignore]
    fn altyazi_oynarken_eklenir() {
        let video = std::env::var("TORBANK_TEST_VIDEO").expect("TORBANK_TEST_VIDEO");
        let sub = std::path::PathBuf::from(std::env::var("TORBANK_TEST_SUB").expect("TORBANK_TEST_SUB"));
        let (gonder, gelen) = std::sync::mpsc::channel();
        let (ipc_gonder, ipc_al) = std::sync::mpsc::channel();
        let ipc_gonder = std::sync::Mutex::new(ipc_gonder);
        let cancel = Arc::new(AtomicBool::new(false));
        let dur = cancel.clone();
        let is = std::thread::spawn(move || {
            let emit = |e| {
                if let Event::Playing { ipc, .. } = e {
                    ipc_gonder.lock().unwrap().send(ipc.unwrap()).unwrap();
                }
            };
            let extra = vec!["--mute=yes".to_string()];
            run_player(&Config::default(), &video, "Deneme", &[], PlayOptions::default(), dur, &emit, String::new(), None, extra, false, Some(gelen))
        });
        let ipc = ipc_al.recv_timeout(Duration::from_secs(10)).unwrap();
        std::thread::sleep(Duration::from_secs(4));
        let konum = crate::player::query(&ipc, &["time-pos"]).unwrap()[0].expect("oynatma altyazıyı bekledi");
        assert!(konum > 0.5, "{konum}");
        gonder.send(GecAltyazi { hint: Default::default(), subs: vec![sub.clone()], note: "1 altyazı eklendi".into(), oturdu: false }).unwrap();
        std::thread::sleep(Duration::from_secs(2));
        let v = crate::player::query_values(&ipc, &["sid", "track-list"]).unwrap();
        let izler = v[1].clone().unwrap();
        println!("konum {konum:.1}, sid {:?}", v[0]);
        let secili = izler.as_array().unwrap().iter().find(|t| t["type"] == "sub" && t["selected"] == true).expect("altyazı seçilmedi");
        println!("{secili}");
        let turkce_gomulu = std::env::var("TORBANK_TEST_GOMULU").is_ok();
        assert_eq!(secili["external"] == true, !turkce_gomulu);
        assert_ne!(secili["title"], "Forced");
        assert!(izler.as_array().unwrap().iter().any(|t| t["external"] == true));
        cancel.store(true, Ordering::Relaxed);
        assert_eq!(is.join().unwrap().unwrap().note, "1 altyazı eklendi");
    }
}

#[cfg(test)]
mod altyazi_yenileme_testleri {
    use super::*;

    /// Elle çalıştırılır (mpv gerekir). TORBANK_TEST_VIDEO: herhangi bir video.
    /// Altyazılar eşitlenip yenilenirken açık/kapalı oluşu ve seçili olanı değişmez.
    #[test]
    #[ignore]
    fn yenilenen_altyazi_acilmaz() {
        let video = std::env::var("TORBANK_TEST_VIDEO").expect("TORBANK_TEST_VIDEO");
        let klasor = std::env::temp_dir().join("torbank-yenile-test");
        std::fs::create_dir_all(&klasor).unwrap();
        let dosya = |ad: &str| {
            let p = klasor.join(ad);
            std::fs::write(&p, "1\n00:00:00,000 --> 00:10:00,000\nDeneme\n").unwrap();
            p
        };
        let subs = vec![dosya("f.tur.0.srt"), dosya("f.tur.1.srt"), dosya("f.eng.0.srt")];
        let (ipc_gonder, ipc_al) = std::sync::mpsc::channel();
        let ipc_gonder = std::sync::Mutex::new(ipc_gonder);
        let cancel = Arc::new(AtomicBool::new(false));
        let dur = cancel.clone();
        let is = std::thread::spawn(move || {
            let emit = |e| {
                if let Event::Playing { ipc, .. } = e {
                    ipc_gonder.lock().unwrap().send(ipc.unwrap()).unwrap();
                }
            };
            let opts = PlayOptions { ses_dili: Some("tr".into()), ..PlayOptions::default() };
            let extra = vec!["--mute=yes".to_string(), "--sub-auto=no".to_string()];
            run_player(&Config::default(), &video, "Deneme", &[], opts, dur, &emit, String::new(), None, extra, false, None)
        });
        let ipc = ipc_al.recv_timeout(Duration::from_secs(10)).unwrap();
        let uyu = || std::thread::sleep(Duration::from_millis(700));
        std::thread::sleep(Duration::from_secs(3));
        for (p, ad) in subs.iter().zip(["Türkçe", "Türkçe 2", "İngilizce"]) {
            crate::player::command(&ipc, serde_json::json!(["sub-add", p.display().to_string(), "auto", ad, "tr"]));
            uyu();
        }
        let secili = || {
            let v = crate::player::query_values(&ipc, &["current-tracks/sub/external-filename"]).unwrap().remove(0);
            v.and_then(|x| x.as_str().map(|x| std::path::Path::new(x).file_name().unwrap().to_string_lossy().to_string()))
        };
        let yenile = || {
            let izler = harici_izler(&ipc);
            for p in &subs {
                crate::player::altyazi_yenile(&ipc, iz_bul(&izler, p).expect("iz yok"));
            }
            uyu();
            assert_eq!(harici_izler(&ipc).len(), 3);
        };
        assert_eq!(secili(), None);
        yenile();
        yenile();
        assert_eq!(secili(), None, "kapalı altyazı açıldı");
        let id = iz_bul(&harici_izler(&ipc), &subs[0]).unwrap();
        crate::player::command(&ipc, serde_json::json!(["set_property", "sid", id]));
        uyu();
        yenile();
        yenile();
        assert_eq!(secili().as_deref(), Some("f.tur.0.srt"), "seçili altyazı değişti");
        crate::player::command(&ipc, serde_json::json!(["set_property", "sid", "no"]));
        uyu();
        // eski yol: mpv'nin yenilemesi kapalı altyazıyı açıyor
        let id = iz_bul(&harici_izler(&ipc), &subs[2]).unwrap();
        crate::player::command(&ipc, serde_json::json!(["sub-reload", id]));
        uyu();
        assert_eq!(secili().as_deref(), Some("f.eng.0.srt"));
        cancel.store(true, Ordering::Relaxed);
        is.join().unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&klasor);
    }
}

#[cfg(test)]
mod dil_testleri {
    use super::*;

    /// Elle çalıştırılır (mpv ve sahte sunucu gerekir). TORBANK_TEST_VIDEO: Rusça (varsayılan)
    /// ve Almanca ses, içinde yalnız İngilizce altyazı; TORBANK_TEST_SUB: "….eng.srt".
    #[test]
    #[ignore]
    fn altyazilida_kendi_sesi_ve_yalniz_turkce() {
        let video = std::env::var("TORBANK_TEST_VIDEO").unwrap();
        let sub = std::path::PathBuf::from(std::env::var("TORBANK_TEST_SUB").unwrap());
        let cfg = Config { backend_url: std::env::var("TORBANK_TEST_BACKEND").unwrap(), ..Default::default() };
        let ac = |dil: &str, ses_sart: bool, sn: u64| {
            let (gonder, gelen) = std::sync::mpsc::channel();
            gonder.send(GecAltyazi { hint: Default::default(), subs: vec![sub.clone()], note: "x".into(), oturdu: false }).unwrap();
            let cancel = Arc::new(AtomicBool::new(false));
            let (c2, gorulen) = (cancel.clone(), Arc::new(std::sync::Mutex::new(Vec::<(String, String, String)>::new())));
            let g2 = gorulen.clone();
            let emit = move |e| {
                let Event::Playing { ipc: Some(ipc), .. } = e else { return };
                let (c, g) = (c2.clone(), g2.clone());
                std::thread::spawn(move || {
                    for _ in 0..sn * 4 {
                        std::thread::sleep(Duration::from_millis(250));
                        let Some(v) = crate::player::query_values(&ipc, &["current-tracks/audio/lang", "current-tracks/sub/title", "sub-text"]) else { continue };
                        let s = |i: usize| v[i].as_ref().and_then(|x| x.as_str()).unwrap_or("").to_string();
                        g.lock().unwrap().push((s(0), s(1), s(2)));
                    }
                    c.store(true, Ordering::Relaxed);
                });
            };
            let opts = PlayOptions { ses_dili: Some(dil.into()), ses_sart, ..Default::default() };
            let o = run_player(&cfg, &video, "Deneme", &[], opts, cancel, &emit, String::new(), None, vec!["--mute=yes".into()], true, Some(gelen)).unwrap();
            let g = gorulen.lock().unwrap().clone();
            (o, g)
        };
        let (o, g) = ac("de", true, 10);
        println!("{g:?}");
        assert!(!o.yanlis_ses);
        assert!(g.iter().all(|(a, _, _)| a.is_empty() || a == "ger"));
        assert!(g.iter().any(|(_, t, y)| t == "Türkçe (AI)" && y.contains("satır")));
        assert!(g.iter().all(|(_, _, y)| !y.contains("line")), "yabancı altyazı göründü");
        // Fransızca yapım: bu kopyada Fransızca yok, hemen kapanır
        assert!(ac("fr", true, 10).0.yanlis_ses);
        assert!(!ac("fr", false, 4).0.yanlis_ses);
    }
}

#[cfg(test)]
mod ai_tests {
    /// Elle çalıştırılır: mpv + sahte sunucu (TORBANK_TEST_BACKEND) gerekir.
    #[test]
    #[ignore]
    fn ai_translation_adds_track() {
        let backend = std::env::var("TORBANK_TEST_BACKEND").unwrap();
        let ipc = std::env::var("TORBANK_TEST_IPC").unwrap();
        let sub = std::path::PathBuf::from(std::env::var("TORBANK_TEST_SUB").unwrap());
        super::start_ai_translation(backend, ipc.clone(), vec![sub], "Test".into(), 0.0, false);
        std::thread::sleep(std::time::Duration::from_secs(3));
        let tracks = crate::player::query(&ipc, &["track-list/count"]).unwrap();
        assert!(tracks[0].unwrap() >= 4.0, "{tracks:?}");
    }
}

#[cfg(test)]
mod goruntu_testleri {
    use super::*;

    /// Elle çalıştırılır (mpv ve sunucu gerekir). TORBANK_TEST_KOPYA: {"url","hash","target"} dosyası,
    /// TORBANK_TEST_SUB: "….tur.srt", TORBANK_TEST_BACKEND: sunucu adresi.
    #[test]
    #[ignore]
    fn cozunurluk_degisir() {
        let al = |k: &str| std::env::var(k).unwrap();
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(al("TORBANK_TEST_KOPYA")).unwrap()).unwrap();
        let cfg = Config { backend_url: al("TORBANK_TEST_BACKEND"), ..Default::default() };
        crate::backend::set_base(&cfg);
        let kopya = crate::goruntu::Kopya { hash: j["hash"].as_str().unwrap().into(), target: serde_json::from_value(j["target"].clone()).unwrap() };
        let sub = std::path::PathBuf::from(al("TORBANK_TEST_SUB"));
        let (gonder, gelen) = std::sync::mpsc::channel();
        gonder.send(GecAltyazi { hint: Default::default(), subs: vec![sub], note: "x".into(), oturdu: false }).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        let emit = move |e| {
            if let Event::Progress(p, d) = &e {
                println!("ilerleme {p:.1}/{d:.1}");
            }
            let Event::Playing { ipc: Some(ipc), .. } = e else { return };
            let c = c2.clone();
            std::thread::spawn(move || {
                let t0 = Instant::now();
                let oku = |ne: &str| {
                    let v = crate::player::query_values(&ipc, &["time-pos", "width", "current-tracks/audio/lang", "current-tracks/audio/codec", "current-tracks/sub/title", "pause", "user-data/torbank/boy", "idle-active"]).unwrap_or_default();
                    println!("{:5.1} {ne}: {}", t0.elapsed().as_secs_f64(), v.iter().map(|x| x.as_ref().map(|x| x.to_string()).unwrap_or("-".into())).collect::<Vec<_>>().join(" "));
                    v
                };
                let en = || crate::player::query(&ipc, &["width", "time-pos"]).map(|v| (v[0].unwrap_or(0.0) as i64, v[1].unwrap_or(0.0))).unwrap_or_default();
                let bekle = |w: i64, sn: u64| {
                    let t = Instant::now();
                    while (en().0 != w || en().1 < 60.0) && t.elapsed().as_secs() < sn {
                        std::thread::sleep(Duration::from_millis(300));
                    }
                    std::thread::sleep(Duration::from_secs(3));
                };
                let sec = |b: u32| crate::player::command(&ipc, serde_json::json!(["set_property", "user-data/torbank/boy_sec", b]));
                bekle(3840, 60);
                oku("asil");
                sec(720);
                std::thread::sleep(Duration::from_secs(2));
                oku("istendi");
                bekle(1280, 90);
                oku("720");
                crate::player::command(&ipc, serde_json::json!(["seek", 600, "relative+exact"]));
                std::thread::sleep(Duration::from_secs(12));
                oku("600 ileri");
                crate::player::command(&ipc, serde_json::json!(["set_property", "pause", true]));
                sec(2160);
                bekle(3840, 60);
                oku("asila dondu, duraklamis");
                crate::player::command(&ipc, serde_json::json!(["set_property", "pause", false]));
                std::thread::sleep(Duration::from_secs(3));
                oku("suruyor");
                c.store(true, Ordering::Relaxed);
            });
        };
        let opts = PlayOptions { ses_dili: Some("tr".into()), start: Some(3600.0), kopya: Some(kopya), ..Default::default() };
        let o = run_player(&cfg, j["url"].as_str().unwrap(), "Deneme", &[], opts, cancel, &emit, String::new(), None, vec!["--mute=yes".into()], false, Some(gelen)).unwrap();
        println!("son konum {:?}", o.position);
    }
}

#[cfg(test)]
mod dublaj_testleri {
    use super::*;

    /// Elle çalıştırılır: cargo test --features deneme -- --ignored dublaj_iyi (giriş yapılmış test
    /// sürümü gerekir). TORBANK_TEST_MPV: mpv yolu, TORBANK_TEST_IMDB / TORBANK_TEST_AD: film.
    #[test]
    #[ignore]
    fn dublaj_iyi_goruntuyle_acilir() {
        let al = |k: &str| std::env::var(k).unwrap();
        let cfg = Config { player: al("TORBANK_TEST_MPV"), embed_player: false, max_quality: 0, ..Config::load() };
        crate::backend::set_base(&cfg);
        let tb = TorBox::new(cfg.effective_key());
        let target = Target {
            title: al("TORBANK_TEST_AD"),
            imdb: Some(al("TORBANK_TEST_IMDB")),
            season: None,
            episode: None,
            kitsu: None,
            turkish: false,
            ses_dili: Some("tr".into()),
        };
        let hepsi = crate::hazirlik::kaynaklar(&tb, &target).0;
        let s = crate::sources::best(&crate::sources::dublajli(&hepsi, true), |s| cfg.quality_ok(&s.tags), true).unwrap().clone();
        println!("dublajlı kopya: {} {:?}", s.title.lines().next().unwrap_or_default(), s.tags);
        println!("görüntü kopyası: {:?}", crate::hazirlik::goruntu_kopyasi(&hepsi, &s, |s| cfg.quality_ok(&s.tags)).map(|g| (g.title, g.tags)));
        let t0 = Instant::now();
        crate::hazirlik::birlesik_hazirla(&tb, &cfg, &target, &s, &hepsi);
        println!("ölçüm {:.1} sn", t0.elapsed().as_secs_f64());
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        let t0 = Instant::now();
        let emit = move |e| {
            if let Event::Status(s) = &e {
                println!("{:5.1} {s}", t0.elapsed().as_secs_f64());
            }
            let Event::Playing { ipc: Some(ipc), .. } = e else { return };
            let c = c2.clone();
            std::thread::spawn(move || {
                for _ in 0..12 {
                    std::thread::sleep(Duration::from_secs(2));
                    let v = crate::player::query_values(&ipc, &["time-pos", "width", "current-tracks/audio/lang", "current-tracks/audio/external", "audio-delay", "avsync", "sid", "frame-drop-count"]).unwrap_or_default();
                    println!("{:5.1} {}", t0.elapsed().as_secs_f64(), v.iter().map(|x| x.as_ref().map(|x| x.to_string()).unwrap_or("-".into())).collect::<Vec<_>>().join(" "));
                }
                c.store(true, Ordering::Relaxed);
            });
        };
        let opts = PlayOptions { start: Some(1800.0), ses_dili: Some("tr".into()), ..Default::default() };
        let _ = watch(&tb, &cfg, &target, &s, opts, cancel, emit);
    }
}
