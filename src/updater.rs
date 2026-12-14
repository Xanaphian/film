//! Uygulama içi otomatik güncelleme: GitHub Releases'teki son sürümü kontrol eder,
//! bu platforma ait dosyayı indirir ve çalışan programın yerine koyar.

use crate::http::{Result, CLIENT};
use serde_json::Value;
use std::time::Duration;

pub const REPO: &str = "Xanaphian/film";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub asset_url: Option<String>,
    pub page: String,
}

/// Bu platform için release dosyasının adı (release.yml ile aynı olmalı).
pub fn asset_name() -> &'static str {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "torbank-windows-x86_64.exe"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "torbank-macos-aarch64"
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "torbank-macos-x86_64"
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "torbank-linux-x86_64"
    } else {
        "unsupported"
    }
}

fn parse_ver(s: &str) -> Option<semver::Version> {
    semver::Version::parse(s.trim().trim_start_matches('v')).ok()
}

/// API kullanmadan: github.com/<repo>/releases/latest son sürümün etiket
/// sayfasına yönlendirir; dosya da sabit "latest/download" adresinden iner.
fn check_by_redirect() -> Result<Option<Release>> {
    let resp = CLIENT
        .get(format!("https://github.com/{REPO}/releases/latest"))
        .timeout(Duration::from_secs(15))
        .send()
        .map_err(|e| format!("Güncelleme kontrolü başarısız: {e}"))?;
    let tag = resp.url().path().rsplit('/').next().unwrap_or_default().to_string();
    let (Some(latest), Some(current)) = (parse_ver(&tag), parse_ver(CURRENT)) else {
        return Err(format!("Güncelleme kontrolü: HTTP {}", resp.status()));
    };
    if latest <= current {
        return Ok(None);
    }
    let want = asset_name();
    let asset_url = (want != "unsupported").then(|| format!("https://github.com/{REPO}/releases/download/{tag}/{want}"));
    let page = format!("https://github.com/{REPO}/releases/tag/{tag}");
    Ok(Some(Release { version: latest.to_string(), notes: String::new(), asset_url, page }))
}

/// Daha yeni bir sürüm varsa döndürür.
pub fn check() -> Result<Option<Release>> {
    if crate::config::DENEME {
        return Ok(None);
    }
    let resp = CLIENT
        .get(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(15))
        .send()
        .map_err(|e| format!("Güncelleme kontrolü başarısız: {e}"))?;
    if resp.status().as_u16() == 404 {
        return Ok(None); // henüz release yok
    }
    if matches!(resp.status().as_u16(), 403 | 429) {
        // GitHub API'nin saatlik sınırı doldu (aynı internet adresini paylaşan
        // kullanıcılarda olur): sınırsız sayfa yönlendirmesine bak
        return check_by_redirect();
    }
    if !resp.status().is_success() {
        return Err(format!("Güncelleme kontrolü: HTTP {}", resp.status()));
    }
    let v: Value = resp.json().map_err(|e| e.to_string())?;
    let tag = v.get("tag_name").and_then(Value::as_str).unwrap_or_default();
    let (Some(latest), Some(current)) = (parse_ver(tag), parse_ver(CURRENT)) else {
        return Ok(None);
    };
    if latest <= current {
        return Ok(None);
    }
    let want = asset_name();
    let asset_url = v
        .get("assets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|a| a.get("name").and_then(Value::as_str) == Some(want))
        .and_then(|a| a.get("browser_download_url").and_then(Value::as_str))
        .map(String::from);
    // Bu platformun dosyası henüz yüklenmediyse (derleme sürüyor) sonra tekrar bakılır
    if asset_url.is_none() && asset_name() != "unsupported" {
        return Ok(None);
    }
    Ok(Some(Release {
        version: latest.to_string(),
        notes: v.get("body").and_then(Value::as_str).unwrap_or_default().to_string(),
        asset_url,
        page: v.get("html_url").and_then(Value::as_str).unwrap_or_default().to_string(),
    }))
}

/// Yeni sürümü indirip mevcut programın yerine koyar.
/// Başarılı olursa yeniden başlatmak için programın yolunu döndürür.
pub fn install(rel: &Release) -> Result<std::path::PathBuf> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let url = rel
        .asset_url
        .as_ref()
        .ok_or("Bu platform için güncelleme dosyası yok; release sayfasından indirin.")?;
    let bytes = CLIENT
        .get(url)
        .timeout(Duration::from_secs(600))
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.bytes())
        .map_err(|e| format!("İndirme başarısız: {e}"))?;
    if bytes.len() < 1_000_000 {
        return Err("İndirilen dosya bozuk görünüyor".into());
    }
    let tmp = std::env::temp_dir().join(format!("torbank-update-{}", rel.version));
    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }
    self_replace::self_replace(&tmp).map_err(|e| format!("Güncelleme kurulamadı: {e}"))?;
    let _ = std::fs::remove_file(&tmp);
    Ok(exe)
}

/// Güncel programı yeniden başlatır.
pub fn restart(exe: &std::path::Path) -> ! {
    let _ = std::process::Command::new(exe).spawn();
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(parse_ver("v0.2.0").unwrap() > parse_ver("0.1.9").unwrap());
        assert!(parse_ver(CURRENT).is_some());
    }
}
