# torbank

TorBox hesabınızla film, dizi ve anime arayıp **mevcut en yüksek kalitede** (4K, REMUX, IMAX, Dolby Vision, HDR, Atmos…) izlemenizi sağlayan Rust masaüstü uygulaması.

## Nasıl çalışır?

1. **Katalog**: Filmler ve diziler [Cinemeta](https://v3-cinemeta.strem.io)'dan, animeler [Kitsu](https://anime-kitsu.strem.fun)'dan gelir (anahtar gerekmez). Popüler listeler ve arama var.
2. **Kaynaklar**: Seçtiğiniz film/bölüm için TorBox'un kendi arama API'si ve yedek olarak Torrentio taranır. Her kaynağın TorBox önbelleğinde olup olmadığı kontrol edilir.
3. **Kalite sıralaması**: Önce *anında açılan* (TorBox önbelleğindeki) kaynaklar, sonra kalite puanı: 4K > 1080p > 720p, REMUX > BluRay > WEB-DL, IMAX / Dolby Vision / HDR / Atmos / TrueHD bonusu; CAM/TS kayıtları en alta atılır.
4. **İzle**: Kaynak TorBox hesabınıza eklenir, hazır olunca doğru dosya (bölüm eşleştirmesiyle) seçilir, TorBox akış linki alınır ve **mpv** ile açılır.
5. **Altyazı**: OpenSubtitles'tan tercih ettiğiniz dillerde (varsayılan Türkçe, sonra İngilizce) altyazı indirilip oynatıcıya eklenir. Videonun içindeki gömülü altyazılar da mpv'de seçilebilir.
6. **TorBox Kütüphanem**: Hesabınızdaki mevcut torrentleri listeler ve doğrudan oynatır.

## Kurulum

1. [Rust](https://rustup.rs) kurun (ya da GitHub Actions'ın ürettiği hazır dosyayı indirin: *Actions → build → Artifacts*).
2. [mpv](https://mpv.io/installation/) kurun ve PATH'te olsun (Windows: `scoop install mpv` ya da `winget install mpv`; macOS: `brew install mpv`). VLC de yedek olarak denenir.
3. Derleyip çalıştırın:

```bash
cargo run --release
```

Linux'ta derleme için: `libssl-dev libxkbcommon-dev libgl1-mesa-dev` paketleri gerekir.

## TorBox API anahtarı (gizli!)

Anahtar **asla koda veya repoya yazılmaz**. Üç yoldan biriyle verin:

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

Modüller: `catalog` (Cinemeta/Kitsu), `sources` (kaynak + kalite puanı), `torbox` (TorBox API), `subs` (altyazı), `play` (izleme akışı), `player` (mpv/VLC), `app` (egui arayüzü).
