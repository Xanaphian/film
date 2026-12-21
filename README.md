# torbank

TorBox hesabınızla film, dizi ve anime arayıp **mevcut en yüksek kalitede** (4K, REMUX, IMAX, Dolby Vision, HDR, Atmos…) izlemenizi sağlayan Rust masaüstü uygulaması.

## Nasıl çalışır?

1. **Katalog**: Filmler ve diziler [Cinemeta](https://v3-cinemeta.strem.io)'dan, animeler [Kitsu](https://anime-kitsu.strem.fun)'dan gelir (anahtar gerekmez). Popüler listeler ve arama var.
2. **Kaynaklar**: Seçtiğiniz film/bölüm için Torrentio ve TorrentsDB aynı anda taranır (TorBox'un kendi arama API'si 2026'da kapandı). Her kaynağın TorBox önbelleğinde olup olmadığı kontrol edilir.
3. **Kalite sıralaması**: Önce *anında açılan* (TorBox önbelleğindeki) kaynaklar, sonra kalite puanı: 4K > 1080p > 720p, REMUX > BluRay > WEB-DL, IMAX / Dolby Vision / HDR / Atmos / TrueHD bonusu; CAM/TS kayıtları en alta atılır.
4. **İzle**: Kaynak TorBox hesabınıza eklenir, hazır olunca doğru dosya (bölüm eşleştirmesiyle) seçilir, TorBox akış linki alınır ve **mpv** ile *uygulama penceresinin içinde* oynatılır (ayrı pencere açılmaz; Ayarlar'dan kapatılabilir). ESC / q ile kapatıp uygulamaya dönersiniz.
5. **Altyazı**: Yalnız Türkçe altyazı gösterilir: videonun içindeki ya da OpenSubtitles'taki Türkçe açılır, yoksa İngilizcesi yapay zekâyla parça parça Türkçeye çevrilir. Çevrilmemiş satır boş kalır, yabancı dilde satır çıkmaz. Bozuk Türkçe karakterler (Ã¼, ÅŸ…) ve eski Windows-1254 kodlamalı dosyalar otomatik düzeltilir. Sunucu videonun sesini baştan sona dinler (Silero VAD) ve altyazıyı **parça parça** konuşmalara oturtur; videonun içinde tam bir metin altyazı varsa (her dilde) ses yerine onun zamanlamasını örnek alır: başka kopyadan gelen altyazılardaki reklam arası/kesim farkları ve kare hızı farkı satır düzeyinde düzeltilir; videoya ait olmayan altyazı tespit edilip aynı dildeki uyan altyazıya geçilir. Sonuç video başına saklanır, sonra açanlara baştan düzgün gelir. Oynatma ne altyazının inmesini ne eşitlemeyi bekler: film hemen açılır, altyazı gelince eklenir, önce izlenen yerin çevresi dinlenir ve düzeltme oynarken uygulanır. Altyazı boyutu ve konumu Ayarlar'dan ve oynatırken altyazı menüsünden (bilgisayar ve telefon) ayarlanır.
6. **Altyazılı / Dublaj**: Yabancı yapımın sayfasında "Altyazılı" seçilidir, dublajlı kopyası varsa yanında "Dublaj" çıkar. Altyazılıda hep yapımın kendi dili çalar; açılan kopyada o ses yoksa kendiliğinden başka kopyaya geçilir. Seçim devam ederken, sonraki bölümde ve indirirken korunur; dublajlı kopya yoksa altyazılı açılır.
7. **Kaldığın yerden devam et**: İzlediğiniz yer kaydedilir; ana sayfadaki karttan tek tıkla aynı saniyeden devam edersiniz.
8. **Kütüphane**: TorBox hesabınızdaki mevcut torrentleri listeler ve doğrudan oynatır.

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

## Sunucu ve anahtarlar

Uygulama (ve ileride telefon, tablet, TV uygulamaları) yalnızca Watch Naphian sunucusuyla konuşur. TorBox, TMDB, kaynak bulma ve kalite sıralaması, altyazı (kodlama düzeltmesiyle), intro geçme, spor, katalog ve YouTube işleri sunucuda yapılır:

- `server/app.py` (FastAPI): hesap, profil, sosyal, yapay zekâ ve oturum kontrolü; `/api/cekirdek/*` isteklerini çekirdeğe aktarır.
- `src/cekirdek.rs` (`naphian-cekirdek`, Rust): uygulamayla **aynı modülleri** (catalog, tmdb, torbox, sources, subs, skip, spor) anahtarlarla çalıştırır. Derleme: `cargo build --release --bin naphian-cekirdek --no-default-features --features sunucu`.
- `server/youtube.py`: YouTube araması ve akışı (yt-dlp sunucuda; görüntü sunucudan akar).

Ortak anahtarlar **asla koda, repoya ya da exe'ye yazılmaz**; yalnızca sunucudaki `/etc/naphian.env` dosyasındadır (`TORBOX_API_KEY`, `TMDB_API_KEY`). Kurulum ve güncelleme: `server/deploy.sh`.

Kullanıcı *Ayarlar*'dan kendi TorBox ya da TMDB anahtarını girerse o işler doğrudan kendi hesabıyla yapılır. Anahtar işletim sisteminin kullanıcı ayar klasörüne kaydedilir (repo dışında):
  - Windows: `%APPDATA%\torbank\torbank\config\config.toml`
  - macOS: `~/Library/Application Support/app.torbank.torbank/config.toml`
  - Linux: `~/.config/torbank/config.toml`

## Notlar

- Kaynak eklentilerinden biri çalışmazsa öbürünün sonuçları yine listelenir.
- Önbellekte olmayan bir kaynak seçerseniz TorBox önce indirir; durum çubuğunda ilerleme görünür, *İptal* ile vazgeçebilirsiniz.
- Ayarlar'daki "Sadece anında açılan kaynakları göster" seçeneği beklemeden izlemek içindir.

## Geliştirme

```bash
cargo test     # kalite puanlama ve dosya seçimi testleri
cargo build
```

Modüller: `catalog` (Cinemeta/Kitsu), `sources` (kaynak + kalite puanı), `torbox` (TorBox API), `subs` (altyazı + kodlama düzeltme), `play` (izleme akışı), `player` (mpv gömme + IPC), `history` (kaldığın yer), `theme` (renkler, yazı tipleri), `app` (egui arayüzü).

Yazı tipi: [Inter](https://rsms.me/inter/) (SIL Open Font License, `assets/fonts/LICENSE-Inter.txt`).
