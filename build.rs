// Windows: exe simgesi ve ürün bilgisi
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rustc-check-cfg=cfg(oynatici_icinde)");
    println!("cargo:rerun-if-env-changed=OYNATICI_ZIP");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // İçine konacak mpv: yayında OYNATICI_ZIP zorunlu verilir, geliştirirken
        // target/oynatici'ye bakılır; yoksa uygulama bilgisayarda kurulu mpv'yi arar
        let verilen = std::env::var("OYNATICI_ZIP").ok().filter(|p| !p.is_empty());
        let zorunlu = verilen.is_some();
        let yol = std::path::PathBuf::from(verilen.unwrap_or_else(|| "target/oynatici/mpv-windows.zip".into()));
        println!("cargo:rerun-if-changed={}", yol.display());
        match std::fs::canonicalize(&yol) {
            Ok(p) => {
                println!("cargo:rustc-env=OYNATICI_YOLU={}", p.display());
                println!("cargo:rustc-cfg=oynatici_icinde");
            }
            Err(e) if zorunlu => panic!("oynatıcı bulunamadı: {} ({e})", yol.display()),
            Err(_) => {}
        }
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        let ad = if std::env::var("CARGO_FEATURE_DENEME").is_ok() { "Watch Naphian Test" } else { "Watch Naphian" };
        res.set("ProductName", ad);
        res.set("FileDescription", ad);
        res.set("CompanyName", "Naphian");
        if let Err(e) = res.compile() {
            println!("cargo:warning=simge eklenemedi: {e}");
        }
    }
}
