use once_cell::sync::Lazy;
use reqwest::blocking::Client;
use std::time::Duration;

pub static CLIENT: Lazy<Client> = Lazy::new(|| {
    Client::builder()
        .user_agent(concat!("torbank/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(30))
        .build()
        .expect("HTTP istemcisi oluşturulamadı")
});

pub type Result<T> = std::result::Result<T, String>;

pub fn get_json(url: &str) -> Result<serde_json::Value> {
    let resp = CLIENT.get(url).send().map_err(|e| format!("{url}: {e}"))?;
    let status = resp.status();
    let text = resp.text().map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("{url}: HTTP {status}"));
    }
    serde_json::from_str(&text).map_err(|e| format!("{url}: JSON hatası: {e}"))
}

/// `&'static str` tutan alanları (kalite etiketi, yorum kaynağı, atlama türü)
/// JSON'dan okumak için: sunucu çekirdeğinden gelen yanıtlar bunlarla çözülür.
/// Aynı metin bir kez kalıcı belleğe alınır; değer kümesi küçük ve sabittir.
/// `&'static str` için takma ad: serde `&str` alanlarını kendiliğinden ödünç
/// almaya çalışır; takma ad bunu önler (okuma `sabit::tek` ile yapılır).
pub type Sabit = &'static str;

pub mod sabit {
    use once_cell::sync::Lazy;
    use serde::{Deserialize, Deserializer};
    use std::collections::HashSet;
    use std::sync::Mutex;

    static HAVUZ: Lazy<Mutex<HashSet<&'static str>>> = Lazy::new(|| Mutex::new(HashSet::new()));

    pub fn intern(s: &str) -> &'static str {
        let mut h = HAVUZ.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(x) = h.get(s) {
            return x;
        }
        let x: &'static str = Box::leak(s.to_string().into_boxed_str());
        h.insert(x);
        x
    }

    pub fn tek<'de, D: Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
        Ok(intern(&String::deserialize(d)?))
    }

    pub fn liste<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<&'static str>, D::Error> {
        Ok(Vec::<String>::deserialize(d)?.iter().map(|s| intern(s)).collect())
    }
}
