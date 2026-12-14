//! Altyazının videoyla aynı kopyadan (aynı kesim, aynı kare hızı) gelip
//! gelmediğini tahmin eder. OpenSubtitles her altyazı için yayın adını, grubunu,
//! kaynağını (BluRay, WEB, CAM…) ve fps'ini verir; videonun dosya adıyla
//! karşılaştırılır. Aynı kopyanın altyazısı zaten tam oturur; diğerleri
//! sunucuda bu altyazıya göre hizalanır (icizler.rs).

/// Kaynak ailesi: aynı ailedeki kopyalar genellikle aynı kesimdir.
pub fn kaynak(s: &str) -> Option<&'static str> {
    let s = s.to_lowercase();
    let t: Vec<&str> = s.split(|c: char| !c.is_ascii_alphanumeric()).filter(|x| !x.is_empty()).collect();
    let var = |k: &[&str]| t.iter().any(|x| k.contains(x));
    if var(&["cam", "hdcam", "camrip", "ts", "hdts", "telesync", "tc", "telecine", "hdtc"]) {
        Some("cam")
    } else if var(&["bluray", "bdrip", "brrip", "bdremux", "remux", "bd", "uhd"]) || s.contains("blu-ray") {
        Some("bluray")
    } else if var(&["web", "webrip", "webdl", "amzn", "nf", "dsnp", "hmax", "atvp", "itunes", "hulu"]) || s.contains("web-dl") {
        Some("web")
    } else if var(&["hdtv", "pdtv", "dsr", "tvrip"]) {
        Some("hdtv")
    } else if var(&["dvdrip", "dvd", "dvdscr", "dvd5", "dvd9"]) {
        Some("dvd")
    } else {
        None
    }
}

/// Dosya adının sonundaki yayın grubu: "…x264-SPARKS.mkv" → "sparks".
pub fn grup(ad: &str) -> Option<String> {
    let govde = ad.rsplit(['/', '\\']).next().unwrap_or(ad);
    let govde = govde.strip_suffix(".mkv").or_else(|| govde.strip_suffix(".mp4")).or_else(|| govde.strip_suffix(".srt")).unwrap_or(govde);
    let g = govde.rsplit('-').next()?;
    let g: String = g.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    (g.len() >= 2 && g.len() <= 20 && g.len() < govde.len()).then(|| g.to_lowercase())
}

fn parcalar(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|x| x.len() >= 2)
        .map(String::from)
        .collect()
}

/// Altyazının bu videoya uyumu. 100 ve üstü: büyük ihtimalle aynı kopya
/// (zamanlaması güvenilir, hizalamaya kaynak olabilir).
pub fn uyum(hash_eslesti: bool, yayin: &str, sub_grup: &str, sub_kaynak: &str, dosya: Option<&str>) -> i32 {
    let mut p = 0;
    if hash_eslesti {
        p += 1000;
    }
    let sk = kaynak(sub_kaynak).or_else(|| kaynak(yayin));
    if sk == Some("cam") {
        p -= 80;
    }
    let Some(dosya) = dosya.filter(|d| !d.is_empty()) else { return p };
    let vk = kaynak(dosya);
    if vk.is_some() && vk == sk {
        p += 40;
    }
    let sg = if sub_grup.trim().is_empty() { grup(yayin) } else { Some(sub_grup.trim().to_lowercase()) };
    if let (Some(a), Some(b)) = (grup(dosya), sg) {
        if a == b {
            p += 60;
        }
    }
    // ortak sözcükler (çözünürlük, kodek, sürüm adı)
    let a = parcalar(dosya);
    let b = parcalar(yayin);
    if !a.is_empty() && !b.is_empty() {
        let ortak = b.iter().filter(|x| a.contains(x)).count() as f64;
        p += (20.0 * ortak / b.len().max(1) as f64) as i32;
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kaynak_ve_grup() {
        assert_eq!(kaynak("Inception.2010.1080p.BluRay.x264-SPARKS.mkv"), Some("bluray"));
        assert_eq!(kaynak("Show.S01E02.1080p.AMZN.WEB-DL.DDP5.1.H.264-NTb"), Some("web"));
        assert_eq!(kaynak("Inception.2010.TS.XviD.h00ker"), Some("cam"));
        assert_eq!(kaynak("Telesync"), Some("cam"));
        assert_eq!(grup("Inception.2010.1080p.BluRay.x264-SPARKS.mkv").as_deref(), Some("sparks"));
        assert_eq!(grup("Film"), None);
    }

    #[test]
    fn ayni_kopya_one_gecer() {
        let d = Some("Inception.2010.1080p.BluRay.x264-SPARKS.mkv");
        let ayni = uyum(false, "Inception.2010.1080p.BluRay.x264-SPARKS", "SPARKS", "BluRay", d);
        let cam = uyum(false, "Inception.2010.CAM.Xvid-LKRG", "LKRG", "Cam", d);
        let web = uyum(false, "Inception.2010.1080p.WEB-DL.x264-GRP", "GRP", "Web", d);
        assert!(ayni >= 100, "{ayni}");
        assert!(web < 100 && web > cam, "{web} {cam}");
        assert!(uyum(true, "", "", "", None) >= 100);
    }
}
