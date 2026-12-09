# torbank

TorBox hesabınızla film, dizi ve anime arayıp **mevcut en yüksek kalitede** (4K, REMUX, IMAX, Dolby Vision, HDR, Atmos…) izlemenizi sağlayan Rust masaüstü uygulaması.

## Nasıl çalışır?

1. **Katalog**: Filmler ve diziler [Cinemeta](https://v3-cinemeta.strem.io)'dan, animeler [Kitsu](https://anime-kitsu.strem.fun)'dan gelir (anahtar gerekmez). Popüler listeler ve arama var.
2. **Kaynaklar**: Seçtiğiniz film/bölüm için TorBox'un kendi arama API'si ve yedek olarak Torrentio taranır. Her kaynağın TorBox önbelleğinde olup olmadığı kontrol edilir.
3. **Kalite sıralaması**: Önce *anında açılan* (TorBox önbelleğindeki) kaynaklar, sonra kalite puanı: 4K > 1080p > 720p, REMUX > BluRay > WEB-DL, IMAX / Dolby Vision / HDR / Atmos / TrueHD bonusu; CAM/TS kayıtları en alta atılır.
4. **İzle**: Kaynak TorBox hesabınıza eklenir, hazır olunca doğru dosya (bölüm eşleştirmesiyle) seçilir, TorBox akış linki alınır ve **mpv** ile *uygulama penceresinin içinde* oynatılır (ayrı pencere açılmaz; Ayarlar'dan kapatılabilir). ESC / q ile kapatıp uygulamaya dönersiniz.
5. **Altyazı**: OpenSubtitles'tan tercih ettiğiniz dillerde (varsayılan Türkçe, sonra İngilizce) altyazı indirilip oynatıcıya eklenir. Bozuk Türkçe karakterler (Ã¼, ÅŸ…) ve eski Windows-1254 kodlamalı dosyalar otomatik düzeltilir. Videonun içindeki gömülü altyazılar da mpv'de seçilebilir.
6. **Kaldığın yerden devam et**: İzlediğiniz yer kaydedilir; ana sayfadaki karttan tek tıkla aynı saniyeden devam edersiniz.
7. **Kütüphane**: TorBox hesabınızdaki mevcut torrentleri listeler ve doğrudan oynatır.

## İndirme (ilk kurulum)

1. [Releases sayfasından](https://github.com/Xanaphian/film/releases/latest) sisteminize uygun dosyayı indirin:
   - Windows: `torbank-windows-x86_64.exe`
   - Mac (M1/M2/M3/M4): `torbank-macos-aarch64` · Intel Mac: `torbank-macos-x86_64`
   - Linux: `torbank-linux-x86_64`
2. [mpv](https://mpv.io/installation/) kurun (videoyu oynatan program):
   - Windows: `winget install --id shinchiro.mpv -e` (ya da `scoop install mpv`)
   - macOS: `brew install mpv`
   - Linux: `sudo apt install mpv`
3. Uygulamayı açın:
   - **Windows**: SmartScreen "Windows bilgisayarınızı korudu" derse *Ek bilgi → Yine de çalıştır*. Dosyayı kalıcı bir klasöre (ör. `C:\Program Files\torbank` veya Masaüstü) koyun.
   - **macOS**: Terminal'de bir kez çalıştırın:
     `chmod +x ~/Downloads/torbank-macos-aarch64 && xattr -d com.apple.quarantine ~/Downloads/torbank-macos-aarch64`
     sonra dosyaya çift tıklayın (ya da sağ tık → Aç).
   - **Linux**: `chmod +x torbank-linux-x86_64 && ./torbank-linux-x86_64`
4. Hepsi bu. Resmi sürümlerde ortak bir TorBox anahtarı gömülüdür; isterseniz *Ayarlar*'dan kendi anahtarınızı girebilirsiniz.

## Otomatik güncelleme

Uygulama her açılışta GitHub'daki son sürümü kontrol eder. Yeni sürüm varsa üstte mavi bir şerit çıkar: *Şimdi güncelle* yeni dosyayı indirir, eskisinin yerine koyar ve uygulamayı yeniden başlatır. *Ayarlar → Güncellemeleri kontrol et* ile elle de bakabilirsiniz.

Yeni sürüm yayınlamak (geliştirici için): `Cargo.toml` içindeki `version` değerini artırıp `main`'e gönderin. `release` iş akışı tüm platformlar için derleyip `vX.Y.Z` adıyla release açar.

## Kaynak koddan derleme

[Rust](https://rustup.rs) kurulu olmalı:

```bash
cargo run --release
```

Linux'ta derleme için: `libssl-dev libxkbcommon-dev libgl1-mesa-dev` paketleri gerekir.

## TorBox API anahtarı (gizli!)

Anahtar **asla koda veya repoya yazılmaz**. Resmi sürümler derlenirken GitHub Actions gizli değişkeni `TORBANK_DEFAULT_KEY` içindeki anahtar programa gömülür (kullanıcı kendi anahtarını girmezse bu kullanılır). Kendi anahtarınızı üç yoldan biriyle verebilirsiniz:

- **Uygulama içinden**: *Ayarlar* sekmesi → anahtarı yapıştırın → *Kaydet*. Anahtar işletim sisteminizin kullanıcı ayar klasörüne kaydedilir (repo dışında):
  - Windows: `%APPDATA%\torbank\torbank\config\config.toml`
  - macOS: `~/Library/Application Support/app.torbank.torbank/config.toml`
  - Linux: `~/.config/torbank/config.toml`
- **Ortam değişkeni**: `TORBOX_API_KEY=... cargo run --release`
- **.env dosyası**: `.env.example` dosyasını `.env` olarak kopyalayıp anahtarı yazın. `.env` ve `config.toml` `.gitignore`'dadır.

Anahtarınız bir yerde paylaşıldıysa TorBox panelinden (Settings → API) yenilemeniz önerilir.

## Notlar

- TorBox arama API'si ücretli plan ister; çalışmazsa Torrentio sonuçları yine listelenir.
- Önbellekte olmayan bir kaynak seçerseniz TorBox önce indirir; durum çubuğunda ilerleme görünür, *İptal* ile vazgeçebilirsiniz.
- Ayarlar'daki "Sadece anında açılan kaynakları göster" seçeneği beklemeden izlemek içindir.

## Geliştirme

```bash
cargo test     # kalite puanlama ve dosya seçimi testleri
cargo build
```

Modüller: `catalog` (Cinemeta/Kitsu), `sources` (kaynak + kalite puanı), `torbox` (TorBox API), `subs` (altyazı + kodlama düzeltme), `play` (izleme akışı), `player` (mpv gömme + IPC), `history` (kaldığın yer), `theme` (renkler, yazı tipleri), `app` (egui arayüzü).

Yazı tipi: [Inter](https://rsms.me/inter/) (SIL Open Font License, `assets/fonts/LICENSE-Inter.txt`).
