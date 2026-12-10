//! Uygulamadaki "uzak" çağrılar: TorBox, TMDB, kaynak bulma, altyazı, spor ve
//! katalog işleri Watch Naphian sunucusundaki çekirdekte (naphian-cekirdek)
//! çalışır. Paylaşılan anahtarlar yalnızca sunucuda durur; telefon, tablet ve
//! TV uygulamaları da aynı uçları kullanır.
//!
//! Aynı modüller sunucu çekirdeğine de derlenir; orada `etkin()` false döner ve
//! iş yerel olarak (anahtarlarla) yapılır.

use crate::http::Result;
use serde::de::DeserializeOwned;
use serde_json::Value;

pub fn etkin() -> bool {
    true
}

pub fn cagir<T: DeserializeOwned>(yol: &str, girdi: Value) -> Result<T> {
    let v = crate::backend::cekirdek(yol, girdi)?;
    serde_json::from_value(v).map_err(|e| format!("Sunucu yanıtı okunamadı ({yol}): {e}"))
}

/// Watch Naphian oturum jetonu (sunucuya giden diğer istekler için).
pub fn jeton() -> String {
    crate::backend::token()
}
