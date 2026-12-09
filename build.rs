// Windows: exe simgesi ve ürün bilgisi
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Watch Naphian");
        res.set("FileDescription", "Watch Naphian");
        res.set("CompanyName", "Naphian");
        if let Err(e) = res.compile() {
            println!("cargo:warning=simge eklenemedi: {e}");
        }
    }
}
