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
    /// İndirilecek altyazı dilleri (ISO 639-2), öncelik sırasıyla.
    pub sub_langs: Vec<String>,
    /// Yalnızca TorBox'ta önbellekte olan (anında açılan) kaynakları göster.
    pub only_cached: bool,
    /// Videoyu ayrı pencere yerine uygulamanın içinde oynat
    pub embed_player: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            player: "mpv".into(),
            sub_langs: vec!["tur".into(), "eng".into()],
            only_cached: false,
            embed_player: true,
        }
    }
}

/// Derleme sırasında GitHub gizli değişkeninden gömülen varsayılan anahtar
/// (repoda yer almaz). Kullanıcı kendi anahtarını girerse o kullanılır.
pub const DEFAULT_KEY: Option<&str> = option_env!("TORBANK_DEFAULT_KEY");

impl Config {
    /// Kullanılacak anahtar: kullanıcınınki, yoksa gömülü varsayılan.
    pub fn effective_key(&self) -> String {
        if !self.api_key.trim().is_empty() {
            self.api_key.trim().to_string()
        } else {
            DEFAULT_KEY.unwrap_or("").trim().to_string()
        }
    }

    pub fn has_default_key() -> bool {
        DEFAULT_KEY.map(|k| !k.trim().is_empty()).unwrap_or(false)
    }

    pub fn path() -> Option<PathBuf> {
        directories::ProjectDirs::from("app", "torbank", "torbank")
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
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let s = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, s).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(path)
    }
}
