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
    directories::ProjectDirs::from("app", "torbank", "torbank").map(|d| d.data_dir().join("downloads.json"))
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
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            if let Ok(s) = serde_json::to_string_pretty(items) {
                let _ = std::fs::write(p, s);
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
    pub fn remove(&self, key: &str, delete_file: bool) {
        self.cancel(key);
        if let Ok(mut l) = self.items.lock() {
            if let Some(it) = l.iter().find(|i| i.key == key) {
                if delete_file {
                    if let Some(p) = &it.path {
                        let _ = std::fs::remove_file(p);
                        let _ = std::fs::remove_file(p.with_extension("part"));
                    }
                    for s in &it.subs {
                        let _ = std::fs::remove_file(s);
                    }
                }
            }
            l.retain(|i| i.key != key);
            Self::save(&l);
        }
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
            let res = me.run(&item, source, &tb, &cfg, &cancel, &repaint);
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
        let dest = item.path.clone().unwrap_or_else(|| dir.join(format!("{}.{ext}", safe_name(&item.label()))));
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

        // Dosya: önce .part olarak iner, bitince adı düzeltilir. Yarım kalırsa kaldığı yerden devam eder.
        let part = dest.with_extension("part");
        let have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .timeout(None::<Duration>)
            .build()
            .map_err(|e| e.to_string())?;
        let mut req = client.get(&url);
        if have > 0 {
            req = req.header("Range", format!("bytes={have}-"));
        }
        let mut resp = req.send().and_then(|r| r.error_for_status()).map_err(|e| format!("İndirme başlatılamadı: {e}"))?;
        let resumed = have > 0 && resp.status().as_u16() == 206;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(resumed)
            .truncate(!resumed)
            .open(&part)
            .map_err(|e| format!("Dosya yazılamadı: {e}"))?;
        let mut done = if resumed { have } else { 0 };
        let total = if resumed { have + resp.content_length().unwrap_or(0) } else { resp.content_length().unwrap_or(size) };
        self.update(&key, |i| {
            i.state = State::Downloading;
            i.total = total.max(size);
            i.done = done;
            i.status = "İniyor".into();
        }, true);

        let mut buf = vec![0u8; 256 * 1024];
        let mut tick = Instant::now();
        let mut since = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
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
                self.update(&key, |i| {
                    i.done = done;
                    i.speed = speed;
                }, false);
                tick = Instant::now();
                since = 0;
                repaint();
            }
        }
        file.flush().map_err(|e| e.to_string())?;
        drop(file);
        if dest.exists() {
            let _ = std::fs::remove_file(&dest);
        }
        std::fs::rename(&part, &dest).map_err(|e| format!("Dosya taşınamadı: {e}"))?;
        self.update(&key, |i| {
            i.done = done;
            i.total = done;
        }, true);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_for_windows() {
        assert_eq!(safe_name("Dune: Part Two"), "Dune Part Two");
        assert_eq!(safe_name("A/B?  C."), "A B C");
    }
}
