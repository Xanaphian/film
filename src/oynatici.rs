//! Uygulamanın içinde gelen oynatıcı (mpv). Windows'ta exe'ye zip olarak gömülüdür; ilk
//! açılışta kullanıcının klasörüne çıkarılır, silinir ya da bozulursa yeniden çıkarılır.
//! Kurulum gerekmez. Mac'te uygulama paketinin içindedir (player.rs `candidates`).

use std::path::{Path, PathBuf};

#[cfg(oynatici_icinde)]
mod icinde {
    use super::*;
    use std::io::{Cursor, Read};
    use std::sync::Mutex;

    static ZIP: &[u8] = include_bytes!(env!("OYNATICI_YOLU"));
    const DOSYALAR: [&str; 5] = ["mpv.exe", "vulkan-1.dll", "msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"];
    const LISANS: &str = "Oynatıcı: mpv (https://mpv.io), GPL-2.0-or-later.\r\n\
        Değiştirilmemiş resmî derleme; kaynak kodu: https://github.com/mpv-player/mpv\r\n";
    /// Bu çalışmada denendi mi ve açılıyor mu
    static DENENDI: Mutex<Option<bool>> = Mutex::new(None);

    /// Oynatıcı sürümü değişince başka klasöre çıksın (eskisi o an çalışıyor olabilir)
    fn surum() -> String {
        // FNV-1a: baştan, ortadan, sondan örnek yeter (zip'in sonunda bütün dosyaların sağlaması var)
        let n = ZIP.len();
        let ornek = ZIP[..4096.min(n)].iter().chain(&ZIP[n.saturating_sub(4096)..]);
        let h = ornek.fold(0xcbf2_9ce4_8422_2325u64 ^ n as u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3));
        format!("{h:016x}")
    }

    pub fn kok() -> PathBuf {
        crate::config::klasorler().map(|d| d.data_local_dir().to_path_buf()).unwrap_or_else(std::env::temp_dir).join("oynatici")
    }

    fn saglam(dir: &Path) -> bool {
        let Ok(mut z) = zip::ZipArchive::new(Cursor::new(ZIP)) else { return false };
        DOSYALAR.iter().all(|ad| {
            let boy = z.by_name(ad).map(|f| f.size()).ok();
            boy.is_some() && std::fs::metadata(dir.join(ad)).ok().map(|m| m.len()) == boy
        })
    }

    pub fn cikar(kok: &Path) -> std::io::Result<PathBuf> {
        let hedef = kok.join(surum());
        if saglam(&hedef) {
            return Ok(hedef);
        }
        // yarım kalan dosya hiçbir zaman çalıştırılmasın: yana yaz, bitince adını değiştir
        let gecici = kok.join(format!("yeni-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&gecici);
        std::fs::create_dir_all(&gecici)?;
        let mut z = zip::ZipArchive::new(Cursor::new(ZIP)).map_err(std::io::Error::other)?;
        for ad in DOSYALAR {
            let mut f = z.by_name(ad).map_err(std::io::Error::other)?;
            let mut v = Vec::with_capacity(f.size() as usize);
            f.read_to_end(&mut v)?; // sağlaması tutmazsa hata verir
            std::fs::write(gecici.join(ad), v)?;
        }
        std::fs::write(gecici.join("LISANS.txt"), LISANS)?;
        let _ = std::fs::remove_dir_all(&hedef);
        let r = std::fs::rename(&gecici, &hedef);
        if r.is_err() {
            let _ = std::fs::remove_dir_all(&gecici);
        }
        // aynı anda açılan ikinci pencere önce çıkarmış olabilir
        if saglam(&hedef) {
            return Ok(hedef);
        }
        r.map(|_| hedef)
    }

    pub fn hazir() -> Option<PathBuf> {
        let mut d = DENENDI.lock().unwrap_or_else(|e| e.into_inner());
        if *d == Some(false) {
            return None;
        }
        let dir = cikar(&kok()).or_else(|_| cikar(&std::env::temp_dir().join("naphian-oynatici"))).ok()?;
        let exe = dir.join("mpv.exe");
        if d.is_none() {
            use std::os::windows::process::CommandExt;
            let iyi = std::process::Command::new(&exe)
                .args(["--config=no", "--version"])
                .creation_flags(0x0800_0000)
                .output()
                .is_ok_and(|o| o.status.success());
            *d = Some(iyi);
            if !iyi {
                return None;
            }
            // önceki sürümlerin oynatıcıları (çalışan varsa silinmez, sonraki açılışta silinir)
            for e in dir.parent().and_then(|k| std::fs::read_dir(k).ok()).into_iter().flatten().flatten() {
                if e.path() != dir {
                    let _ = std::fs::remove_dir_all(e.path());
                }
            }
        }
        Some(exe)
    }
}

/// Uygulamanın içindeki oynatıcı; yoksa ya da bu bilgisayarda açılmıyorsa `None`.
pub fn hazir() -> Option<PathBuf> {
    #[cfg(oynatici_icinde)]
    return icinde::hazir();
    #[cfg(not(oynatici_icinde))]
    None
}

/// Verilen program uygulamanın içinden çıkan oynatıcı mı?
pub fn bizim(bin: &str) -> bool {
    Path::new(bin).ancestors().any(|p| p.file_name().is_some_and(|n| n == "oynatici" || n == "naphian-oynatici"))
}

#[cfg(all(test, oynatici_icinde))]
mod tests {
    use super::*;

    #[test]
    fn cikar_bozulursa_yeniden_cikar() {
        let kok = std::env::temp_dir().join(format!("oynatici-test-{}", std::process::id()));
        let d = icinde::cikar(&kok).unwrap();
        let exe = d.join("mpv.exe");
        let boy = std::fs::metadata(&exe).unwrap().len();
        assert!(boy > 10_000_000);
        std::fs::write(&exe, b"bozuk").unwrap();
        assert_eq!(icinde::cikar(&kok).unwrap(), d);
        assert_eq!(std::fs::metadata(&exe).unwrap().len(), boy);
        std::fs::remove_file(d.join("vulkan-1.dll")).unwrap();
        icinde::cikar(&kok).unwrap();
        assert!(d.join("vulkan-1.dll").is_file());
        let _ = std::fs::remove_dir_all(&kok);
    }
}
