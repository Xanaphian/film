//! İndirmeler: film/bölüm dosyası TorBox'tan doğrudan Masaüstü/Watch Naphian
//! klasörüne iner, Türkçe altyazılar yanına kaydedilir.
//!
//! Kayıtlar `downloads.json` dosyasında tutulur (çevrimdışı kütüphane). Her kayıt
//! katalog kimliği, sezon/bölüm ve dosya yolunu içerdiği için ileride telefon
//! uygulaması ya da hesap senkronu aynı listeyi kullanabilir.

use crate::catalog::Target;
use crate::config::Config;
use crate::sources::{self, Source};
use crate::torbox::TorBox;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum State {
    #[default]
    Preparing,
    Downloading,
    Done,
    Failed,
    Canceled,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Item {
    /// Film/bölüm anahtarı (geçmişle aynı biçim)
    pub key: String,
    pub meta_id: String,
    pub kind: String,
    pub stype: String,
    pub title: String,
    pub poster: Option<String>,
    pub background: Option<String>,
    pub imdb: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub kitsu: Option<(String, u32)>,
    /// Kaynak (yeniden denemede aynı sürüm kullanılır)
    pub hash: String,
    pub source_title: String,
    /// Seçilen ses dili ("tr" dublaj, başka kod orijinal)
    pub ses_dili: Option<String>,
    pub path: Option<PathBuf>,
    pub subs: Vec<PathBuf>,
    pub total: u64,
    pub done: u64,
    pub state: State,
    pub status: String,
    pub created: u64,
    /// Yapıştırılan bağlantı ya da magnet (film değil, genel indirme)
    pub baglanti: Option<String>,
    /// Bağlantının TorBox'taki indirme kimliği
    pub tb_id: Option<i64>,
    #[serde(skip)]
    pub speed: u64,
}

impl Item {
    pub fn label(&self) -> String {
        match (self.season, self.episode) {
            (Some(s), Some(e)) => format!("{} · S{s:02}E{e:02}", self.title),
            _ => self.title.clone(),
        }
    }

    pub fn target(&self) -> Target {
        Target {
            title: self.title.clone(),
            imdb: self.imdb.clone(),
            season: self.season,
            episode: self.episode,
            kitsu: self.kitsu.clone(),
            turkish: false,
            ses_dili: self.ses_dili.clone(),
        }
    }

    pub fn progress(&self) -> f32 {
        if self.total > 0 {
            (self.done as f64 / self.total as f64).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }

    pub fn active(&self) -> bool {
        matches!(self.state, State::Preparing | State::Downloading)
    }
}

fn store_path() -> Option<PathBuf> {
    crate::config::klasorler().map(|d| d.data_dir().join("downloads.json"))
}

/// İndirme klasörü: Masaüstü/Watch Naphian
pub fn folder() -> PathBuf {
    let base = directories::UserDirs::new()
        .and_then(|u| u.desktop_dir().map(Path::to_path_buf))
        .or_else(|| directories::UserDirs::new().map(|u| u.home_dir().to_path_buf()))
        .unwrap_or_else(std::env::temp_dir);
    base.join("Watch Naphian")
}

fn safe_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { ' ' } else { c })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches('.').chars().take(120).collect()
}

#[derive(Clone)]
pub struct Downloads {
    pub items: Arc<Mutex<Vec<Item>>>,
    cancels: Arc<Mutex<std::collections::HashMap<String, Arc<AtomicBool>>>>,
}

impl Downloads {
    pub fn load() -> Self {
        let mut items: Vec<Item> = store_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        for it in items.iter_mut() {
            if it.active() {
                it.state = State::Failed;
                it.status = "Yarıda kaldı · tekrar dene ile kaldığı yerden devam eder".into();
            }
            if it.state == State::Done && it.path.as_ref().is_some_and(|p| !p.exists()) {
                it.state = State::Failed;
                it.status = "Dosya silinmiş".into();
            }
        }
        Self { items: Arc::new(Mutex::new(items)), cancels: Default::default() }
    }

    pub fn snapshot(&self) -> Vec<Item> {
        self.items.lock().map(|l| l.clone()).unwrap_or_default()
    }

    pub fn get(&self, key: &str) -> Option<Item> {
        self.items.lock().ok()?.iter().find(|i| i.key == key).cloned()
    }

    fn save(items: &[Item]) {
        if let Some(p) = store_path() {
            if let Ok(s) = serde_json::to_string_pretty(items) {
                let _ = crate::config::kayit_yaz(&p, &s);
            }
        }
    }

    fn update(&self, key: &str, f: impl FnOnce(&mut Item), persist: bool) {
        if let Ok(mut l) = self.items.lock() {
            if let Some(it) = l.iter_mut().find(|i| i.key == key) {
                f(it);
            }
            if persist {
                Self::save(&l);
            }
        }
    }

    pub fn cancel(&self, key: &str) {
        if let Some(c) = self.cancels.lock().ok().and_then(|m| m.get(key).cloned()) {
            c.store(true, Ordering::Relaxed);
        }
    }

    /// Kaydı listeden siler; `delete_file` ise dosyayı da siler.
    /// Önce listeden çıkar, sonra durdurur: süren indirme listede olmadığını görüp yarım dosyasını siler.
    pub fn remove(&self, key: &str, delete_file: bool) {
        if let Ok(mut l) = self.items.lock() {
            if let Some(it) = l.iter().find(|i| i.key == key) {
                if delete_file {
                    if let Some(p) = &it.path {
                        // çok dosyalı indirme kendi klasöründe durur; indirme klasörünün dışına dokunulmaz
                        if it.baglanti.is_some() && p.is_dir() && p.parent() == Some(folder().as_path()) {
                            let _ = std::fs::remove_dir_all(p);
                        }
                        let _ = std::fs::remove_file(p);
                        let _ = std::fs::remove_file(if it.baglanti.is_some() { parca_yolu(p) } else { p.with_extension("part") });
                    }
                    for s in &it.subs {
                        let _ = std::fs::remove_file(s);
                    }
                }
            }
            l.retain(|i| i.key != key);
            Self::save(&l);
        }
        self.cancel(key);
    }

    /// İndirmeyi başlatır. `source` yoksa en mantıklı sürüm bulunur.
    pub fn start(&self, mut item: Item, source: Option<Source>, tb: TorBox, cfg: Config, repaint: impl Fn() + Send + 'static) {
        let key = item.key.clone();
        if self.get(&key).is_some_and(|i| i.active()) {
            return;
        }
        item.state = State::Preparing;
        item.status = "Hazırlanıyor…".into();
        if item.created == 0 {
            item.created = crate::history::now();
        }
        if let Ok(mut l) = self.items.lock() {
            let prev = l.iter().find(|i| i.key == key).cloned();
            l.retain(|i| i.key != key);
            if let Some(p) = prev {
                // tekrar denemede yarım dosya ve sürüm korunur
                item.path = item.path.or(p.path);
                // başka kopya seçildiyse yarım dosya onun devamı değildir: üstüne yazılsa video bozulur
                let yeni = source.as_ref().map(|s| s.hash.as_str()).unwrap_or(&item.hash);
                if item.baglanti.is_none() && !yeni.is_empty() && !yeni.eq_ignore_ascii_case(&p.hash) {
                    if let Some(y) = &item.path {
                        let _ = std::fs::remove_file(y.with_extension("part"));
                    }
                }
                item.tb_id = item.tb_id.or(p.tb_id);
                if item.hash.is_empty() {
                    item.hash = p.hash;
                    item.source_title = p.source_title;
                }
            }
            l.insert(0, item.clone());
            Self::save(&l);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        if let Ok(mut m) = self.cancels.lock() {
            m.insert(key.clone(), cancel.clone());
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let res = match &item.baglanti {
                Some(a) => me.baglanti_indir(&item, a, &tb, &cancel, &repaint),
                None => me.run(&item, source, &tb, &cfg, &cancel, &repaint),
            };
            match res {
                Ok(()) => me.update(&key, |i| {
                    i.state = State::Done;
                    i.status = "İndirildi".into();
                    i.speed = 0;
                }, true),
                Err(e) => {
                    let canceled = cancel.load(Ordering::Relaxed);
                    me.update(&key, |i| {
                        i.state = if canceled { State::Canceled } else { State::Failed };
                        i.status = if canceled { "İptal edildi".into() } else { e };
                        i.speed = 0;
                    }, true)
                }
            }
            repaint();
        });
    }

    fn run(&self, item: &Item, source: Option<Source>, tb: &TorBox, cfg: &Config, cancel: &AtomicBool, repaint: &dyn Fn()) -> Result<(), String> {
        let key = item.key.clone();
        let status = |s: String| {
            self.update(&key, |i| i.status = s, false);
            repaint();
        };
        let target = item.target();
        let source = match source {
            Some(s) => s,
            None if !item.hash.is_empty() => Source {
                hash: item.hash.clone(),
                title: item.source_title.clone(),
                size: None,
                seeders: None,
                cached: true,
                origin: String::new(),
                filename: None,
                score: 0,
                tags: vec![],
                audio_tr: None,
                sesler: vec![],
            },
            None => {
                status("En iyi sürüm aranıyor…".into());
                let (list, _) = sources::find(tb, &target);
                let uygun = |s: &Source| cfg.quality_ok(&s.tags);
                let dublajli = match target.ses_dili.as_deref() {
                    _ if target.dublaj() => sources::dublajli(&list, false),
                    Some(d) if !target.turkish => sources::orijinal_sesli(&list, d),
                    _ => vec![],
                };
                sources::best(&dublajli, uygun, false)
                    .or_else(|| sources::best(&list, uygun, false))
                    .cloned()
                    .ok_or("Uygun kaynak bulunamadı")?
            }
        };
        self.update(&key, |i| {
            i.hash = source.hash.clone();
            i.source_title = source.title.clone();
        }, true);

        let (url, filename, size) = crate::play::resolve_link(tb, &target, &source, cancel, status)?;
        let ext = Path::new(&filename).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_else(|| "mkv".into());
        let dir = folder();
        std::fs::create_dir_all(&dir).map_err(|e| format!("Klasör oluşturulamadı: {e}"))?;
        let dest = item.path.clone().unwrap_or_else(|| self.film_yolu(&dir, &item.label(), &ext, &key));
        self.update(&key, |i| {
            i.path = Some(dest.clone());
            i.total = size;
        }, true);

        // Altyazılar videonun yanına ("Film.tur.srt") — çevrimdışı da çalışsın
        status("Altyazılar indiriliyor…".into());
        let mut subs = Vec::new();
        // dosya adı + moviehash ile bu sürüme denk (kaymayan) altyazı aranır
        let mut hint = crate::subs::VideoHint { filename: Some(filename.clone()), ..Default::default() };
        if let Some((h, sz)) = crate::subs::moviehash(&url) {
            hint.hash = Some(h);
            hint.size = Some(sz);
        }
        if let Ok(paths) = crate::subs::download(&target, &crate::play::altyazi_dilleri(), 1, &hint) {
            let (tr, diger): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| crate::play::sub_lang(p) == "tur");
            let to = dest.with_extension("tur.srt");
            if let Some(p) = tr.first() {
                if std::fs::copy(p, &to).is_ok() {
                    subs.push(to);
                }
            } else if let Some(p) = diger.first().filter(|_| !target.turkish && !target.dublaj()) {
                // Türkçesi yok: İngilizcesi çevrilip konur. Çeviri olmazsa İngilizcesi
                // saklanır (gösterilmez), izlerken yeniden denenir.
                status("Türkçe altyazı hazırlanıyor…".into());
                let metin = std::fs::read_to_string(p).unwrap_or_default();
                let cikti = match crate::subs::cevir_tam(&cfg.backend(), &metin, &target.title) {
                    Ok(t) => (to, t),
                    Err(_) => (dest.with_extension("eng.srt"), metin),
                };
                if std::fs::write(&cikti.0, cikti.1).is_ok() {
                    subs.push(cikti.0);
                }
            }
        }
        self.update(&key, |i| i.subs = subs, true);

        // Dosya: önce .part olarak iner, bitince adı düzeltilir
        let part = dest.with_extension("part");
        let done = self.dosya_indir(&key, &url, &dest, &part, (0, size), cancel, repaint)?;
        self.update(&key, |i| {
            i.done = done;
            i.total = done;
        }, true);
        Ok(())
    }

    /// Tek dosyayı `part`a indirip bitince `dest`e taşır; yarım kalan kaldığı yerden sürer.
    /// `(onceki, toplam)`: aynı kayıttaki daha önce inmiş dosyalar ve hepsinin boyutu.
    #[allow(clippy::too_many_arguments)]
    fn dosya_indir(&self, key: &str, url: &str, dest: &Path, part: &Path, (onceki, toplam): (u64, u64), cancel: &AtomicBool, repaint: &dyn Fn()) -> Result<u64, String> {
        let mut have = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .timeout(None::<Duration>)
            .build()
            .map_err(|e| e.to_string())?;
        let iste = |have: u64| {
            let mut req = client.get(url);
            if have > 0 {
                req = req.header("Range", format!("bytes={have}-"));
            }
            req.send().map_err(|e| format!("İndirme başlatılamadı: {e}"))
        };
        let mut resp = iste(have)?;
        if have > 0 && resp.status().as_u16() == 416 {
            // istenecek bayt kalmamış: dosya tamamsa yalnız adı düzeltilir, değilse baştan iner
            let boy = resp.headers().get("content-range").and_then(|v| v.to_str().ok()).and_then(|v| v.rsplit('/').next()).and_then(|v| v.parse::<u64>().ok());
            if boy == Some(have) {
                return yerine_koy(part, dest).map(|_| have);
            }
            have = 0;
            resp = iste(0)?;
        }
        let mut resp = resp.error_for_status().map_err(|e| format!("İndirme başlatılamadı: {e}"))?;
        let resumed = have > 0 && resp.status().as_u16() == 206;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(resumed)
            .truncate(!resumed)
            .open(part)
            .map_err(|e| format!("Dosya yazılamadı: {e}"))?;
        let mut done = if resumed { have } else { 0 };
        let total = if resumed { have + resp.content_length().unwrap_or(0) } else { resp.content_length().unwrap_or(0) };
        self.update(key, |i| {
            i.state = State::Downloading;
            i.total = toplam.max(onceki + total);
            i.done = onceki + done;
            i.status = "İniyor".into();
        }, true);

        let mut buf = vec![0u8; 256 * 1024];
        let mut tick = Instant::now();
        let mut since = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                if self.get(key).is_none() {
                    drop(file);
                    let _ = std::fs::remove_file(part); // listeden silindi
                }
                return Err("İptal edildi".into());
            }
            let n = resp.read(&mut buf).map_err(|e| format!("Bağlantı koptu: {e} · tekrar dene ile devam eder"))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n]).map_err(|e| format!("Diske yazılamadı: {e}"))?;
            done += n as u64;
            since += n as u64;
            let el = tick.elapsed();
            if el >= Duration::from_millis(700) {
                let speed = (since as f64 / el.as_secs_f64()) as u64;
                self.update(key, |i| {
                    i.done = onceki + done;
                    i.speed = speed;
                }, false);
                tick = Instant::now();
                since = 0;
                repaint();
            }
        }
        file.flush().map_err(|e| e.to_string())?;
        drop(file);
        if done < total {
            return Err("Bağlantı koptu · tekrar dene ile devam eder".into());
        }
        yerine_koy(part, dest)?;
        Ok(done)
    }

    /// Filmin dosya adı. Aynı adlı başka film (ör. yeniden çevrimi) inmişse ya da iniyorsa
    /// üstüne yazılmaz, sonuna sayı konur.
    fn film_yolu(&self, dir: &Path, ad: &str, uzanti: &str, key: &str) -> PathBuf {
        let l = self.snapshot();
        let ad = safe_name(ad);
        (1..)
            .map(|n| dir.join(if n == 1 { format!("{ad}.{uzanti}") } else { format!("{ad} ({n}).{uzanti}") }))
            .find(|y| {
                // yarım dosya ve altyazılar uzantısız ada göre adlanır: karşılaştırma da öyle
                let govde = y.with_extension("");
                !y.exists() && !l.iter().any(|i| i.key != key && i.path.as_ref().is_some_and(|p| p.with_extension("") == govde))
            })
            .unwrap()
    }

    /// Yapıştırılan bağlantıyı (http ya da magnet) TorBox üzerinden indirmeye başlar.
    pub fn baglanti(&self, adres: &str, tb: TorBox, cfg: Config, repaint: impl Fn() + Send + 'static) -> Result<(), String> {
        let adres = adres.trim();
        let magnet = magnet_hash(adres);
        if adres.to_lowercase().starts_with("magnet:") && magnet.is_none() {
            return Err("Bu magnet okunamadı".into());
        }
        if magnet.is_none() && !(adres.starts_with("https://") || adres.starts_with("http://")) {
            return Err("http ile başlayan bir bağlantı ya da magnet yapıştır".into());
        }
        let key = format!("baglanti:{}", magnet.as_deref().unwrap_or(adres));
        if self.get(&key).is_some_and(|i| i.active()) {
            return Err("Bu zaten iniyor".into());
        }
        let item = Item { key, title: adres_adi(adres), baglanti: Some(adres.to_string()), ..Default::default() };
        self.start(item, None, tb, cfg, repaint);
        Ok(())
    }

    fn baglanti_indir(&self, item: &Item, adres: &str, tb: &TorBox, cancel: &AtomicBool, repaint: &dyn Fn()) -> Result<(), String> {
        let key = item.key.clone();
        let magnet = magnet_hash(adres);
        let bak = |id: i64| if magnet.is_some() { tb.torrent(id) } else { tb.web_durum(id) };
        self.update(&key, |i| i.status = "TorBox'a ekleniyor…".into(), false);
        repaint();
        // yarıda kalan indirme TorBox'ta duruyorsa yeniden eklenmez
        let id = match item.tb_id.filter(|id| bak(*id).is_ok_and(|t| !basarisiz(&t))) {
            Some(id) => id,
            None => match &magnet {
                Some(h) => tb.add_magnet(adres, h)?,
                None => match tb.web_ekle(adres) {
                    Ok(id) => id,
                    // TorBox'ın tanımadığı site: adres doğrudan bir dosyaysa bilgisayara buradan iner
                    Err(e) if e.contains("UNSUPPORTED_SITE") => return self.dogrudan_indir(item, adres, cancel, repaint),
                    Err(e) => return Err(e),
                },
            },
        };
        self.update(&key, |i| i.tb_id = Some(id), true);
        let bas = Instant::now();
        let mut hata = 0;
        let t = loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("İptal edildi".into());
            }
            match bak(id) {
                Ok(t) if t.ready() && !t.files.is_empty() => break t,
                Ok(t) if basarisiz(&t) => {
                    let neden = t.error.filter(|e| !e.is_empty()).unwrap_or(t.download_state);
                    return Err(format!("TorBox indiremedi: {neden}"));
                }
                Ok(t) => {
                    hata = 0;
                    let pct = if t.progress <= 1.0 { t.progress * 100.0 } else { t.progress };
                    self.update(&key, |i| i.status = format!("TorBox indiriyor · %{pct:.0}"), false);
                }
                // yeni eklenen hemen listede görünmeyebilir, bağlantı bir an kopabilir
                Err(e) => {
                    hata += 1;
                    if hata > 8 {
                        return Err(e);
                    }
                }
            }
            repaint();
            if bas.elapsed() > Duration::from_secs(12 * 3600) {
                return Err("TorBox 12 saatte indiremedi".into());
            }
            std::thread::sleep(Duration::from_secs(4));
        };
        let mut dosyalar: Vec<(i64, String, u64)> =
            t.files.iter().map(|f| (f.id, dosya_adi(if f.short_name.is_empty() { &f.name } else { &f.short_name }), f.size)).collect();
        // aynı adlı dosyalar (ör. her klasörde "info.txt") birbirinin üstüne yazılmasın
        let mut gorulen = std::collections::HashSet::new();
        for (id, ad, _) in dosyalar.iter_mut() {
            if !gorulen.insert(ad.to_lowercase()) {
                *ad = format!("{id} {ad}");
            }
        }
        let klasor = dosyalar.len() > 1;
        let ad = match dosyalar.first() {
            Some(tek) if !klasor => tek.1.clone(),
            _ => dosya_adi(if t.name.is_empty() { &item.title } else { &t.name }),
        };
        let toplam: u64 = dosyalar.iter().map(|d| d.2).sum();
        let kok = item.path.clone().unwrap_or_else(|| bos_yol(&folder(), &ad));
        std::fs::create_dir_all(if klasor { kok.as_path() } else { kok.parent().unwrap_or(&kok) }).map_err(|e| format!("Klasör oluşturulamadı: {e}"))?;
        self.update(&key, |i| {
            i.title = ad.clone();
            i.path = Some(kok.clone());
            i.total = toplam;
        }, true);
        let mut inen = 0;
        for (fid, ad, boyut) in dosyalar {
            let dest = if klasor { kok.join(&ad) } else { kok.clone() };
            // tekrar denemede tamamı inmiş olanlar atlanır
            if std::fs::metadata(&dest).is_ok_and(|m| boyut > 0 && m.len() == boyut) {
                inen += boyut;
                continue;
            }
            let url = if magnet.is_some() { tb.stream_link(id, fid)? } else { tb.web_link(id, fid)? };
            inen += self.dosya_indir(&key, &url, &dest, &parca_yolu(&dest), (inen, toplam), cancel, repaint)?;
        }
        self.update(&key, |i| {
            i.done = inen;
            i.total = inen;
        }, true);
        Ok(())
    }
}

impl Downloads {
    fn dogrudan_indir(&self, item: &Item, adres: &str, cancel: &AtomicBool, repaint: &dyn Fn()) -> Result<(), String> {
        let key = item.key.clone();
        self.update(&key, |i| i.status = "Doğrudan indiriliyor…".into(), false);
        repaint();
        let r = crate::http::CLIENT.get(adres).send().and_then(|r| r.error_for_status()).map_err(|_| "Bu adres açılamadı".to_string())?;
        let tur = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        if tur.starts_with("text/html") {
            return Err("Bu siteden indirilemiyor. Dosyanın kendi bağlantısını yapıştır.".into());
        }
        let son = r.url().to_string();
        let boyut = r.content_length().unwrap_or(0);
        drop(r);
        let ad = dosya_adi(&if Path::new(&item.title).extension().is_some() { item.title.clone() } else { adres_adi(&son) });
        let dest = item.path.clone().unwrap_or_else(|| bos_yol(&folder(), &ad));
        std::fs::create_dir_all(folder()).map_err(|e| format!("Klasör oluşturulamadı: {e}"))?;
        self.update(&key, |i| {
            i.title = ad;
            i.path = Some(dest.clone());
            i.total = boyut;
        }, true);
        let n = self.dosya_indir(&key, adres, &dest, &parca_yolu(&dest), (0, boyut), cancel, repaint)?;
        self.update(&key, |i| {
            i.done = n;
            i.total = n;
        }, true);
        Ok(())
    }
}

fn yerine_koy(part: &Path, dest: &Path) -> Result<(), String> {
    if dest.exists() {
        let _ = std::fs::remove_file(dest);
    }
    std::fs::rename(part, dest).map_err(|e| format!("Dosya taşınamadı: {e}"))
}

/// "film.zip" → "film.zip.part"
fn parca_yolu(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(".part");
    s.into()
}

fn basarisiz(t: &crate::torbox::TbTorrent) -> bool {
    let d = t.download_state.to_lowercase();
    !t.ready() && (d.contains("fail") || d.contains("error"))
}

/// Magnetin btih özeti (40 hane onaltılık ya da 32 hane base32)
fn magnet_hash(s: &str) -> Option<String> {
    let q = s.strip_prefix("magnet:?")?;
    let h = q.split('&').find_map(|p| p.strip_prefix("xt=urn:btih:"))?.to_lowercase();
    (matches!(h.len(), 32 | 40) && h.chars().all(|c| c.is_ascii_alphanumeric())).then_some(h)
}

/// TorBox adı gelene kadar listede görünen ad
fn adres_adi(s: &str) -> String {
    let coz = |x: &str| urlencoding::decode(&x.replace('+', " ")).map(|c| c.to_string()).unwrap_or_else(|_| x.to_string());
    let ad = match s.strip_prefix("magnet:?") {
        Some(q) => q.split('&').find_map(|p| p.strip_prefix("dn=")).map(coz).unwrap_or_default(),
        None => {
            let y = s.split("://").nth(1).unwrap_or(s).split(['?', '#']).next().unwrap_or("").trim_end_matches('/');
            coz(y.rsplit('/').next().unwrap_or(y))
        }
    };
    let ad = safe_name(&ad);
    if ad.is_empty() { "İndirme".into() } else { ad }
}

/// Sunucudan gelen ad yalnız dosya adıdır: klasör kısmı ve Windows'ta geçersiz olanlar atılır.
fn dosya_adi(s: &str) -> String {
    let ad = s.rsplit(['/', '\\']).next().unwrap_or(s);
    let p = Path::new(ad);
    let uzanti = p.extension().map(|e| safe_name(&e.to_string_lossy())).filter(|e| !e.is_empty() && e.len() <= 10);
    let govde = match &uzanti {
        Some(_) => safe_name(&p.file_stem().unwrap_or_default().to_string_lossy()),
        None => safe_name(ad),
    };
    // CON, NUL gibi adlar Windows'ta aygıttır
    let ilk = govde.split('.').next().unwrap_or("").to_uppercase();
    let aygit = ["CON", "PRN", "AUX", "NUL"].contains(&ilk.as_str()) || (ilk.len() == 4 && (ilk.starts_with("COM") || ilk.starts_with("LPT")));
    let govde = if govde.is_empty() || aygit { format!("dosya {govde}").trim().to_string() } else { govde };
    match uzanti {
        Some(u) => format!("{govde}.{u}"),
        None => govde,
    }
}

/// Klasörde aynı adda dosya varsa "ad (2).zip"
fn bos_yol(dir: &Path, ad: &str) -> PathBuf {
    let p = Path::new(ad);
    let g = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let u = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut y = dir.join(ad);
    let mut n = 2;
    while y.exists() || parca_yolu(&y).exists() {
        y = dir.join(format!("{g} ({n}){u}"));
        n += 1;
    }
    y
}

#[cfg(test)]
mod baglanti_testleri {
    use super::*;

    #[test]
    fn baglanti_adlari() {
        assert_eq!(adres_adi("https://ornek.com/a/Oyun%20Kurulum.zip?x=1"), "Oyun Kurulum.zip");
        let m = "magnet:?xt=urn:btih:ABCDEF0123456789ABCDEF0123456789ABCDEF01&dn=Ubuntu+24.04";
        assert_eq!(adres_adi(m), "Ubuntu 24.04");
        assert_eq!(magnet_hash(m).unwrap().len(), 40);
        assert_eq!(magnet_hash("magnet:?xt=urn:btih:kisa"), None);
    }

    #[test]
    fn gelen_ad_klasorden_cikamaz() {
        assert_eq!(dosya_adi("../../Windows/a.exe"), "a.exe");
        assert_eq!(dosya_adi("..\\..\\b.zip"), "b.zip");
        assert_eq!(dosya_adi(".."), "dosya");
        assert_eq!(dosya_adi("con.txt"), "dosya con.txt");
        assert_eq!(dosya_adi("a.tar.gz"), "a.tar.gz");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Aralık isteyebilen küçük dosya sunucusu
    fn sunucu(veri: &'static [u8]) -> String {
        let s = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let adres = format!("http://{}/f", s.local_addr().unwrap());
        std::thread::spawn(move || {
            for c in s.incoming() {
                let mut c = c.unwrap();
                let mut b = [0u8; 4096];
                let n = c.read(&mut b).unwrap();
                let istek = String::from_utf8_lossy(&b[..n]).to_lowercase();
                let bas = istek.split("range: bytes=").nth(1).and_then(|x| x.split('-').next()).and_then(|x| x.parse::<usize>().ok());
                let (durum, ek, govde) = match bas {
                    Some(b) if b >= veri.len() => ("416 Range Not Satisfiable", format!("Content-Range: bytes */{}\r\n", veri.len()), &veri[..0]),
                    Some(b) => ("206 Partial Content", String::new(), &veri[b..]),
                    None => ("200 OK", String::new(), veri),
                };
                let _ = write!(c, "HTTP/1.1 {durum}\r\n{ek}Content-Length: {}\r\nConnection: close\r\n\r\n", govde.len());
                let _ = c.write_all(govde);
            }
        });
        adres
    }

    fn bos(items: Vec<Item>) -> Downloads {
        Downloads { items: Arc::new(Mutex::new(items)), cancels: Default::default() }
    }

    #[test]
    fn yarim_dosya_surer_tamami_inmis_olan_takilmaz() {
        let dir = std::env::temp_dir().join(format!("torbank-indir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let adres = sunucu(b"0123456789");
        let (dest, part) = (dir.join("a.mkv"), dir.join("a.part"));
        let d = bos(vec![]);
        // (yarım dosyadaki, sonuç): yok, yarım, tamamı inmiş ama adı düzeltilmemiş, fazlası var
        for yarim in ["", "0123", "0123456789", "0123456789xx"] {
            std::fs::write(&part, yarim).unwrap();
            let n = d.dosya_indir("yok", &adres, &dest, &part, (0, 10), &AtomicBool::new(false), &|| {}).unwrap();
            assert_eq!((n, std::fs::read(&dest).unwrap().as_slice()), (10, &b"0123456789"[..]), "{yarim}");
            assert!(!part.exists());
        }
        // listeden silinen indirme yarım dosya bırakmaz
        std::fs::write(&part, "01").unwrap();
        assert!(d.dosya_indir("yok", &adres, &dest, &part, (0, 10), &AtomicBool::new(true), &|| {}).is_err());
        assert!(!part.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ayni_adli_film_ustune_yazilmaz() {
        let dir = Path::new("/olmayan-klasor");
        let d = bos(vec![Item { key: "tt1".into(), path: Some(dir.join("Dune.mkv")), ..Default::default() }]);
        assert_eq!(d.film_yolu(dir, "Dune", "mp4", "tt2"), dir.join("Dune (2).mp4"));
        assert_eq!(d.film_yolu(dir, "Dune", "mkv", "tt1"), dir.join("Dune.mkv"));
    }

    #[test]
    fn names_are_safe_for_windows() {
        assert_eq!(safe_name("Dune: Part Two"), "Dune Part Two");
        assert_eq!(safe_name("A/B?  C."), "A B C");
    }
}
