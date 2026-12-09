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
