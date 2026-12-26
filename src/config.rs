//! Ayarlar: API anahtarı repoda değil, ortam değişkeninde ya da
//! işletim sisteminin kullanıcı ayar klasöründeki config.toml dosyasında durur.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// TorBox API anahtarı. `TORBOX_API_KEY` ortam değişkeni varsa o kullanılır.
    pub api_key: String,
    /// Oynatıcı komutu (varsayılan: mpv). Tam yol da olabilir.
    pub player: String,
    /// Yalnızca TorBox'ta önbellekte olan (anında açılan) kaynakları göster.
    pub only_cached: bool,
    /// Videoyu ayrı pencere yerine uygulamanın içinde oynat
    pub embed_player: bool,
    /// Altyazı otomatik açılsın
    pub sub_auto: bool,
    /// Altyazı boyutu (eski ayar): 0 küçük, 1 orta, 2 büyük, 3 çok büyük
    pub sub_size: u8,
    /// Altyazı boyutu çarpanı (0.5–2.5). 0 ise eski `sub_size` kullanılır.
    pub sub_scale: f32,
    /// Altyazının alttan yüksekliği (ekran yüksekliğinin %'si, 0 = en alt)
    pub sub_pos: u8,
    /// Altyazı stili: 0 klasik, 1 gölgeli, 2 kalın
    pub sub_style: u8,
    /// Altyazı rengi: 0 beyaz, 1 sarı
    pub sub_color: u8,
    /// Kaldığın yerden devam et
    pub resume: bool,
    /// En yüksek çözünürlük (0 = sınırsız, 1080, 720)
    pub max_quality: u32,
    /// Watch Naphian sunucusu (boşsa varsayılan)
    pub backend_url: String,
    /// TMDB anahtarı (boşsa derlemeye gömülü olan kullanılır)
    pub tmdb_key: String,
    /// Altyazıyı sese göre otomatik eşitle
    pub auto_sync: bool,
    /// Yabancı yapımlarda Türkçe altyazıyı yapay zekâyla otomatik hazırla
    pub ai_subs: bool,
    /// Sol üstte uygulama adının yerine yazan başlık (boşsa uygulama adı)
    pub baslik: String,
}

/// Deneme sürümü ("deneme" özelliği) asıl uygulamadan ayrı durur: adı, klasörü ayrıdır,
/// kendini güncellemez, naphian:// bağlantılarını üstüne almaz.
pub const DENEME: bool = cfg!(feature = "deneme");
pub const UYGULAMA: &str = if DENEME { "Watch Naphian Test" } else { "Watch Naphian" };

pub fn klasorler() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("app", "torbank", if DENEME { "torbank-test" } else { "torbank" })
}

/// Deneme sürümü ilk açılışta asıl uygulamanın oturumunu ve ayarlarını kopyalar
/// (yeniden giriş gerekmesin); sonrasında ikisi birbirine dokunmaz.
pub fn deneme_hazirla() {
    if !DENEME {
        return;
    }
    let (Some(asil), Some(yeni)) = (directories::ProjectDirs::from("app", "torbank", "torbank"), klasorler()) else { return };
    let dosyalar = [
        (asil.config_dir().join("config.toml"), yeni.config_dir().join("config.toml")),
        (asil.data_dir().join("session.json"), yeni.data_dir().join("session.json")),
        (asil.data_dir().join("history.json"), yeni.data_dir().join("history.json")),
        (asil.data_dir().join("local.json"), yeni.data_dir().join("local.json")),
    ];
    for (a, b) in dosyalar {
        if a.exists() && !b.exists() {
            let _ = b.parent().map(std::fs::create_dir_all);
            let _ = std::fs::copy(a, b);
        }
    }
}

/// Kayıt dosyasını yarım bırakmadan yazar: önce yanına, sonra yerine. Yazarken uygulama ya da
/// bilgisayar kapanırsa eski kayıt durur (geçmiş, indirme listesi, oturum silinmesin).
pub fn kayit_yaz(yol: &std::path::Path, icerik: &str) -> std::io::Result<()> {
    if let Some(d) = yol.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut yeni = yol.as_os_str().to_os_string();
    yeni.push(".yeni");
    let yeni = PathBuf::from(yeni);
    std::fs::write(&yeni, icerik)?;
    // virüs programı dosyayı o an tutuyorsa yerine konamaz: doğrudan yazılır
    std::fs::rename(&yeni, yol).or_else(|_| {
        let r = std::fs::write(yol, icerik);
        let _ = std::fs::remove_file(&yeni);
        r
    })
}

pub const DEFAULT_BACKEND: &str = "https://film.xanaphian.com";

pub const SUB_SCALES: [f32; 4] = [0.8, 1.0, 1.25, 1.55];
pub const SUB_SCALE_MIN: f32 = 0.5;
pub const SUB_SCALE_MAX: f32 = 2.5;
pub const SUB_POS_MAX: u8 = 45;
pub const SUB_YELLOW: (u8, u8, u8) = (255, 228, 92);

impl Default for Config {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            player: "mpv".into(),
            only_cached: false,
            embed_player: true,
            sub_auto: true,
            sub_size: 1,
            sub_scale: 0.0,
            sub_pos: 0,
            sub_style: 0,
            sub_color: 0,
            resume: true,
            max_quality: 0,
            backend_url: String::new(),
            tmdb_key: String::new(),
            auto_sync: true,
            ai_subs: true,
            baslik: String::new(),
        }
    }
}

impl Config {
    /// Sol üstte gösterilecek başlık: kullanıcının yazdığı, boşsa uygulamanın adı.
    pub fn baslik(&self) -> &str {
        let b = self.baslik.trim();
        if b.is_empty() { UYGULAMA } else { b }
    }

    /// Kullanılacak TorBox anahtarı: kullanıcınınki. Boşsa TorBox işleri
    /// Watch Naphian sunucusundaki ortak hesapla yapılır (anahtar uygulamada yok).
    pub fn effective_key(&self) -> String {
        self.api_key.trim().to_string()
    }

    /// Altyazı boyutu çarpanı (eski kademeli ayardan da çevrilir)
    pub fn sub_scale(&self) -> f32 {
        if self.sub_scale > 0.0 {
            self.sub_scale.clamp(SUB_SCALE_MIN, SUB_SCALE_MAX)
        } else {
            SUB_SCALES[(self.sub_size as usize).min(3)]
        }
    }

    /// mpv'nin sub-pos değeri (100 = en alt)
    pub fn mpv_sub_pos(&self) -> u8 {
        100 - self.sub_pos.min(SUB_POS_MAX)
    }

    /// Kullanıcının görünüm tercihlerinden mpv seçenekleri
    pub fn mpv_args(&self) -> Vec<String> {
        let mut v = vec![format!("--sub-scale={:.2}", self.sub_scale()), format!("--sub-pos={}", self.mpv_sub_pos())];
        match self.sub_style {
            1 => {
                v.push("--sub-border-size=1".into());
                v.push("--sub-shadow-offset=2.5".into());
            }
            2 => {
                v.push("--sub-bold=yes".into());
                v.push("--sub-border-size=3.5".into());
                v.push("--sub-shadow-offset=0".into());
            }
            _ => {
                v.push("--sub-border-size=3".into());
                v.push("--sub-shadow-offset=0".into());
            }
        }
        if self.sub_color == 1 {
            let (r, g, b) = SUB_YELLOW;
            v.push(format!("--sub-color=#{r:02X}{g:02X}{b:02X}"));
        }
        if !self.sub_auto {
            v.push("--sid=no".into());
        }
        if !self.auto_sync {
            v.push("--script-opts-append=torbank-autosync=no".into());
        }
        v
    }

    /// Sunucu adresi: TORBANK_BACKEND > ayar > varsayılan
    pub fn backend(&self) -> String {
        std::env::var("TORBANK_BACKEND")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if self.backend_url.trim().is_empty() {
                    DEFAULT_BACKEND.to_string()
                } else {
                    self.backend_url.trim().to_string()
                }
            })
            .trim_end_matches('/')
            .to_string()
    }

    /// Kalite sınırına uyuyor mu (etiketlere göre)
    pub fn quality_ok(&self, tags: &[&str]) -> bool {
        match self.max_quality {
            1080 => !tags.iter().any(|t| *t == "4K" || *t == "1440p"),
            720 => !tags.iter().any(|t| *t == "4K" || *t == "1440p" || *t == "1080p"),
            _ => true,
        }
    }

    /// Ortak TorBox hesabı her zaman var (sunucuda).
    pub fn has_default_key() -> bool {
        true
    }

    pub fn path() -> Option<PathBuf> {
        klasorler()
            .map(|d| d.config_dir().join("config.toml"))
    }

    pub fn load() -> Self {
        let _ = dotenvy::dotenv();
        let mut cfg: Config = Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default();
        if let Ok(k) = std::env::var("TORBOX_API_KEY") {
            if !k.trim().is_empty() {
                cfg.api_key = k.trim().to_string();
            }
        }
        cfg
    }

    pub fn save(&self) -> Result<PathBuf, String> {
        let path = Self::path().ok_or("Ayar klasörü bulunamadı")?;
        let s = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        kayit_yaz(&path, &s).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(path)
    }
}
