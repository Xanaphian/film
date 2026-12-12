//! Türk dizi ve filmlerinin resmî YouTube yayınları.
//!
//! Arama ve oynatma Watch Naphian sunucusunda yapılır (server/yerli.py, youtube.py);
//! görüntü ve ses sunucudan akar (YouTube adresleri isteyen IP'ye bağlı olduğu için).

use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Video {
    pub id: String,
    #[serde(rename = "ad")]
    pub title: String,
    #[serde(rename = "kanal")]
    pub channel: String,
}

/// İzleme geçmişinde YouTube'dan izlenenler torrent özeti yerine böyle tutulur
const ON_EK: &str = "yt:";

impl Video {
    pub fn kaynak(&self) -> String {
        format!("{ON_EK}{}", self.id)
    }

    /// Geçmişteki kaynaktan video kimliği (torrent ise `None`)
    pub fn kimlik(hash: &str) -> Option<&str> {
        hash.strip_prefix(ON_EK).filter(|s| !s.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gecmis_kaynagi_gidip_gelir() {
        let v: Video = serde_json::from_value(serde_json::json!({"id":"029AvqTwTcI","ad":"Çukur 1. Bölüm","kanal":"Çukur","sure":8220})).unwrap();
        assert_eq!(v.channel, "Çukur");
        assert_eq!(Video::kimlik(&v.kaynak()), Some("029AvqTwTcI"));
        assert_eq!(Video::kimlik("0123456789abcdef0123456789abcdef01234567"), None);
        assert_eq!(Video::kimlik(""), None);
    }
}
