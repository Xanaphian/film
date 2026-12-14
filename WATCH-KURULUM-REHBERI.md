# Watch uygulamasının kendi kopyanı kurma rehberi

## Sana (insana) not

1. Bilgisayarında boş bir klasör aç, bu dosyayı içine koy.
2. Claude Code'u o klasörde aç ve şunu yaz:

   > WATCH-KURULUM-REHBERI.md dosyasını baştan sona oku. Beni adım adım yönlendirerek kendi kopyamı kur. 1. adımdan başla.

3. Claude'un senin yerine yapamayacağı işler: hesap açmak, ödeme yapmak, şifre ve API anahtarı girmek. Sırası gelince sana söyler.
   **Anahtarları sohbete yapıştırma.** Doğrudan sunucudaki dosyaya yazacaksın (5. adım).

### Önceden hazırla

| Ne | Zorunlu mu | Ne işe yarar |
|---|---|---|
| GitHub hesabı | Evet | Kod orada durur, uygulamalar orada derlenir |
| Ubuntu 24.04 sunucu (VDS), root erişimli | Evet | Bütün iş sunucuda yapılır. Öneri: 4 çekirdek, en az 4 GB RAM |
| TorBox hesabı ve API anahtarı | Evet | Kaynaklar ve oynatma. TorBox'un kendi araması ücretli plan ister |
| TMDB API anahtarı | Önerilir | Oyuncular, yorumlar, Türk yapımları |
| Anthropic API anahtarı | İsteğe bağlı | Altyazı çevirisi ve öneriler. Claude aboneliğinden **ayrı** ücretlenir |
| SubDL / OpenSubtitles.com anahtarı | İsteğe bağlı | Daha çok altyazı |
| Alan adı | İsteğe bağlı | Yoksa ücretsiz `film.1-2-3-4.sslip.io` biçiminde adres kullanılır |

Hesapların ve anahtarların hepsi sana ait olmalı, kimseninkini ortak kullanma. Uygulamayla yalnızca izleme hakkın olan içerikleri izle.

---

# Buradan sonrası Claude için

Kullanıcı, aşağıdaki açık kaynak deponun bağımsız bir kopyasını kuracak. Kullanıcıyla Türkçe ve sade konuş, her seferinde tek adım ver, adımın sonundaki kontrol geçmeden sonrakine geçme.

**Kaynak depo:** https://github.com/Xanaphian/film (herkese açık, `main` dalı; rehber yazılırken sürüm 0.9.14)

## Kurallar

- API anahtarı, şifre ve imza dosyası sohbete, koda ya da depoya yazılmaz. Anahtarları kullanıcı kendisi girer. `/etc/naphian.env` içeriğini ekrana yazdırma.
- Hesap açma, satın alma ve GitHub secret ekleme işlerini kullanıcı yapar.
- **`main`'e push etmek yayın demektir.** `Cargo.toml` sürümünün etiketi depoda yoksa GitHub Actions otomatik release açar ve kurulu uygulamalar kendini günceller. `main`'e push etmeden ve sunucuyu güncellemeden önce kullanıcıya sor.
- 3. adım bitmeden hiçbir şeyi push etme ya da sunucuya kurma. Adresler değişmezse kopya, kaynak projenin sunucusuna bağlanır ve onun güncellemelerini kurar.
- Kaynak projenin sunucusuna istek atma, oradan veri ya da hesap taşıma. Yeni kurulum boş veritabanıyla başlar.

## Yapı

| Parça | Yer | Açıklama |
|---|---|---|
| Masaüstü | `src/` (Rust, egui, mpv) | Windows ve Mac. Program dosyasının adı `torbank` |
| Sunucu | `server/` (Python, FastAPI) | Hesap, profil, yapay zekâ, altyazı eşitleme. Port 8080 |
| Sunucu çekirdeği | `src/cekirdek.rs` (Rust) | Anahtar isteyen işler: TorBox, TMDB, kaynak, altyazı. Yalnız 127.0.0.1:8081 |
| Web sayfaları | `server/pc.html`, `tv.html`, `izle.html` | `/pc`, `/tv` ve birlikte izleme daveti |
| Telefon | `mobil/` (Flutter) | Android. Bilgisayarda Flutter gerekmez, GitHub'da derlenir |
| Yayın | `.github/workflows/`, `server/deploy.sh` | Uygulama derleme ve sunucu kurulumu |

İstemcilerde anahtar yoktur, hepsi sunucuyla konuşur.

## 1. Araçlar ve bilgiler

1. `git --version` ve `gh --version` ile bak. Eksikse Windows'ta:

```powershell
winget install --id Git.Git -e
```

```powershell
winget install --id GitHub.cli -e
```

2. Kullanıcı `gh auth login` ile kendisi giriş yapar.
3. Şunları sor ve not et:
   - GitHub kullanıcı adı ve yeni depo adı (aşağıda `KULLANICI/DEPO`)
   - Uygulamanın yeni adı (aşağıda `YENI AD`) ve varsa logosu (kare PNG)
   - Sunucunun IP adresi
   - Alan adı. Varsa DNS'te bu ada sunucu IP'sini gösteren A kaydı açılır. Yoksa adres `film.<IP, nokta yerine tire>.sslip.io` olur; örneğin 1.2.3.4 için `film.1-2-3-4.sslip.io` (aşağıda `ADRES`)
   - Eski bir akıllı televizyonda da kullanılacak mı (5. adımı etkiler)

**Kontrol:** `gh auth status` giriş yapılmış diyor, sunucuya SSH ile root olarak bağlanılabiliyor.

## 2. Kodu al

```bash
git clone https://github.com/Xanaphian/film.git watch
cd watch
git remote rename origin kaynak
git remote set-url --push kaynak KAPALI
```

GitHub'ın "Fork" düğmesi yerine bu yolu kullan: fork'ta Actions kapalı gelir. Son satır, kaynağa yanlışlıkla push etmeyi engeller.

## 3. Kaynak projeye bağlı yerleri değiştir

### Zorunlu

| Dosya | Şu anki değer | Yeni değer | Değişmezse |
|---|---|---|---|
| `src/config.rs` (`DEFAULT_BACKEND`) | `https://film.xanaphian.com` | `https://ADRES` | Masaüstü başkasının sunucusuna bağlanır |
| `mobil/lib/api.dart` (`sunucu`) | `https://film.xanaphian.com` | `https://ADRES` | Telefon başkasının sunucusuna bağlanır |
| `src/updater.rs` (`REPO`) | `Xanaphian/film` | `KULLANICI/DEPO` | Uygulama kendini kaynak projenin sürümüyle değiştirir |
| `server/deploy.sh` (`REPO`) | `https://github.com/xanaphian/film.git` | `https://github.com/KULLANICI/DEPO.git` | Sunucuya kaynak projenin kodu kurulur |
| `server/deploy.sh` (`DOMAIN`) | varsayılan sslip.io adresi | `DOMAIN="${DOMAIN:-ADRES}"` | Alan adı kullanılıyorsa güncellemede adres sslip.io'ya dönebilir |
| `.github/workflows/mobil.yml` (`--org com.xanaphian`) | `com.xanaphian` | `com.<kendi adı>` | Android'de özgün uygulamayla aynı kimliği taşır, yan yana kurulamaz |
| `.github/workflows/mobil.yml` (`IMZA`) | kaynak projenin parmak izi | 4. adımda çıkan parmak izi | Android derlemesi imza adımında durur |
| `.github/workflows/mac.yml` (`CFBundleIdentifier`) | `com.xanaphian.watchnaphian` | `com.<kendi adı>.<uygulama>` | Mac'te kimlik çakışır |
| `Cargo.toml` (`version`) | `0.9.14` | `1.0.0` | Zorunlu değil, temiz başlangıç için |

### Ad ve görünüm

- Görünen ad: `git grep -n "Watch Naphian"` ile bul, kullanıcıya görünenleri `YENI AD` yap. `build.rs`, `mac.yml` ve `AndroidManifest.xml` (`android:label`) içindekileri unutma. `mac.yml` içinde aynı ad birkaç yolda geçer, hepsini birlikte değiştir.
- Logo: `assets/logo.png`, `assets/icon.ico` ve `mobil/assets/logo.png`.
- `README.md` ve `mobil/KURULUM.md` içindeki bağlantılar.

### Özgün uygulamayla aynı bilgisayara kurulacaksa

Bunlar değişmezse iki uygulama aynı ayar ve oturum dosyasını paylaşır:

- `ProjectDirs::from("app", "torbank", "torbank")`: `backend.rs`, `config.rs`, `downloads.rs`, `history.rs`, `local.rs`. Beşine de aynı yeni adı ver.
- `naphian://` bağlantısı: `src/birlikte.rs` (kayıt defteri satırları ve testler dahil), `src/main.rs`, `server/izle.html`. Hepsinde aynı olmalı.
- `src/birlikte.rs` içindeki `WatchNaphian-acik` ve `naphian-davet.txt`.

### Değiştirme

- `torbank-windows-x86_64.exe`, `torbank-macos-*` dosya adları ve `torbank` program adı: güncelleyici ile iş akışları bu adlarla eşleşir.
- `mobil/pubspec.yaml` içindeki `name: watch_naphian`: testler bu adla içe aktarır.
- Sunucudaki `naphian` servis, kullanıcı ve klasör adları: kullanıcı görmez, `deploy.sh` bunlara dayanır.

**Kontrol:** bu komut yalnızca açıklama satırlarını, test satırını ve belgeleri göstermeli. Çalışan kodda sonuç kalmamalı:

```bash
git grep -niE "xanaphian" -- . ":!Cargo.lock"
```

Rust kuruluysa `cargo test` de çalıştır. Değilse testler push sonrası GitHub'da çalışır.

## 4. Android imza anahtarı (telefon uygulaması istenmiyorsa atla)

Anahtar sabit olmalı, yoksa her yeni APK için eskisini silmek gerekir. Dosyaları depo klasörünün **dışında** tut. Kullanıcı bunları PowerShell'de kendisi çalıştırır:

```powershell
New-Item -ItemType Directory -Force "$env:USERPROFILE\Documents\android-imza"; Set-Location "$env:USERPROFILE\Documents\android-imza"
```

```powershell
& "C:\Program Files\Git\usr\bin\openssl.exe" req -x509 -newkey rsa:4096 -sha256 -days 10000 -nodes -subj "/CN=Watch" -keyout imza.key -out imza.crt
```

Sonraki komut bir şifre belirlemesini ister. Takma ad `naphian` kalmalı, iş akışı bunu arar:

```powershell
& "C:\Program Files\Git\usr\bin\openssl.exe" pkcs12 -export -name naphian -inkey imza.key -in imza.crt -out imza.p12
```

Parmak izini al (gizli değildir):

```powershell
(& "C:\Program Files\Git\usr\bin\openssl.exe" x509 -in imza.crt -noout -fingerprint -sha256).Split('=')[1].Replace(':','').ToLower()
```

Çıkan 64 karakteri `mobil.yml` içindeki `IMZA` değerine yaz. Anahtarı panoya al:

```powershell
[Convert]::ToBase64String([IO.File]::ReadAllBytes("$PWD\imza.p12")) | Set-Clipboard
```

Boş depoyu oluştur:

```bash
gh repo create KULLANICI/DEPO --public
git remote add origin https://github.com/KULLANICI/DEPO.git
```

Depo **herkese açık** olmalı: sunucu kodu, uygulama da güncellemeleri buradan şifresiz indirir.

Kullanıcı GitHub'da depo → Settings → Secrets and variables → Actions → New repository secret yolundan şu ikisini ekler:

| Ad | Değer |
|---|---|
| `ANDROID_KEYSTORE_BASE64` | Panodaki metin |
| `ANDROID_KEYSTORE_PASSWORD` | Belirlediği şifre |

`mobil/KURULUM.md` dört secret sayar ama iş akışı yalnızca bu ikisini kullanır. Kullanıcı `android-imza` klasörünü ve şifreyi yedeklesin; kaybolursa herkes uygulamayı silip yeniden kurmak zorunda kalır.

> Sabit anahtarla imzalama adımı kaynak projede henüz gerçek bir derlemede denenmedi. Android işi "İmzala" adımında hata verirse önce buraya bak.

Telefon uygulaması istenmiyorsa yine de depoyu yukarıdaki iki komutla oluştur.

## 5. Kodu gönder ve sunucuyu kur

### 5a. İlk push

Kullanıcıdan onay al. Bu push ilk sürümü de yayınlar:

```bash
git add -A
git status
git commit -m "Kendi kopyam: adres, ad ve kimlikler"
git push -u origin main
```

Etiketleri **gönderme** (`--tags` kullanma).

### 5b. Anahtar dosyası

Kullanıcı kendi SSH oturumunda (root) çalıştırır:

```bash
install -m 600 /dev/null /etc/naphian.env
nano /etc/naphian.env
```

İçine şunları yazıp kaydeder. `=` çevresinde boşluk olmaz, kullanılmayan isteğe bağlı satırlar silinir:

```
DATA_DIR=/var/lib/naphian
ACCESS_PASSWORD=uygulamaya-ilk-giris-sifresi
TORBOX_API_KEY=
TMDB_API_KEY=
ANTHROPIC_API_KEY=
MONTHLY_BUDGET_USD=10
SUBDL_API_KEY=
OPENSUBTITLES_API_KEY=
OPENSUBTITLES_USERNAME=
OPENSUBTITLES_PASSWORD=
```

- `ACCESS_PASSWORD` uzun olsun; harf ve rakam yeterli. Bunu bilen herkes hesap açabilir ve kullanıcının TorBox ile yapay zekâ hesabını harcar.
- `MONTHLY_BUDGET_USD` sunucunun tahmini aylık yapay zekâ sınırıdır. Yazılmazsa 90 dolar sayılır. Anthropic Console'da da ayrıca harcama sınırı koydur.
- Bu dosya önceden varsa `deploy.sh` ona dokunmaz. Dosyayı önce oluşturmak, bütün anahtarların ilk kurulumda hazır olmasını sağlar.

### 5c. Kurulum

Sağlayıcının güvenlik duvarında 22, 80 ve 443 portları açık olmalı. Eski akıllı televizyonda kullanılacaksa **önce** nginx kur. Betik çalışan nginx bulursa düz http ile açılan `/tv` adresini de ayarlar, yoksa Caddy kurar:

```bash
apt-get update && apt-get install -y nginx
```

Sonra (root olarak):

```bash
curl -fsSL https://raw.githubusercontent.com/KULLANICI/DEPO/main/server/deploy.sh -o /root/deploy.sh
bash /root/deploy.sh
```

İlk kurulum Rust kodunu derlediği için uzun sürebilir.

**Kontrol (sunucuda):**

```bash
curl -s http://127.0.0.1:8080/api/health; echo
curl -s http://127.0.0.1:8081/saglik; echo
```

Beklenen: ilkinde `"ok":true` (Anthropic anahtarı varsa `"ai":true`), ikincisinde `"torbox":true` ve `"tmdb":true`. Ardından tarayıcıda `https://ADRES/pc` açılmalı. `/` adresinin boş ya da 404 olması sorun değildir.

## 6. Uygulamaları indir

1. Deponun **Actions** sekmesinde `release` işinin bitmesini bekle (`gh run list`). Sürüm, dosyalar hazır olana kadar "Pre-release" görünür.
2. **Releases** sayfasından indir:
   - Windows: `torbank-windows-x86_64.exe`. Oynatıcı ayrıca gerekir:

```powershell
winget install --id shinchiro.mpv -e
```

   - Mac: `.dmg` dosyası. Oynatıcı içindedir. İlk açılışta Sistem Ayarları → Gizlilik ve Güvenlik → Yine de Aç.
   - Android: `.apk` dosyası.
3. Windows SmartScreen ve Play Protect uyarısı verir, çünkü uygulama mağazada değil ve ücretli sertifikayla imzalı değil.
4. Uygulamada giriş şifresi (`ACCESS_PASSWORD`) yazılır, hesap ve profil açılır.

**Son kontrol:** hesap açılıyor, arama sonuç veriyor, bir video oynuyor, altyazı geliyor, yarım bırakılan video `/pc` sayfasında "devam et" satırında görünüyor.

## 7. Sonradan değişiklik yapmak

1. Ayrı dalda çalış: `git switch -c sonraki-surum`. Değişiklikleri orada biriktir.
2. Kullanıcı "yayınla" deyince:
   - **Uygulama değiştiyse:** `Cargo.toml` sürümünü artır, `main`'e birleştir, push et. Gerisi otomatik.
   - **Sunucu değiştiyse:** `main`'e push et, sonra sunucuda `bash /root/deploy.sh` çalıştır. Servis yeniden başlar, o an izleyenlerin yayını kesilebilir. `deploy.sh` dosyasının kendisi değiştiyse önce yeniden indir.
   - **Yalnız `tv.html` ya da `pc.html` değiştiyse:** sunucuda kodu çekmek yeter, yeniden başlatma gerekmez.
3. Büyük değişiklikten önce veritabanını yedekle (`/var/lib/naphian`).

Kaynak projedeki yenilikleri almak için:

```bash
git fetch --no-tags kaynak main
git merge kaynak/main
```

Birleştirmeden sonra 3. adımdaki tabloyu ve kontrol komutunu **yeniden** uygula; adresler geri gelmiş olabilir.

## Sorun giderme

| Belirti | Bak |
|---|---|
| "Sunucuya bağlanılamadı" | `systemctl status naphian naphian-cekirdek`, `src/config.rs` adresi, DNS kaydı |
| Site açılmıyor, sertifika hatası | 80 ve 443 portları, A kaydı, `journalctl -u caddy` ya da `journalctl -u nginx` |
| Arama var, kaynak yok | `curl http://127.0.0.1:8081/saglik` içinde `torbox`, TorBox planı, `journalctl -u naphian-cekirdek` |
| "Sunucuda giriş şifresi ayarlanmamış" | `/etc/naphian.env` içinde `ACCESS_PASSWORD` |
| Yapay zekâ çalışmıyor | `ANTHROPIC_API_KEY`, Anthropic bakiyesi, aylık sınır |
| Anahtar değişti, etkisi yok | `systemctl restart naphian naphian-cekirdek` |
| Rust derlemesi "killed" ile duruyor | Bellek yetmiyor: 4 GB takas alanı ekle ya da sunucuyu büyüt |
| Android "Uygulama yüklenmedi" | İmza değişmiş: eskisini kaldır, yenisini kur, 4. adımı kontrol et |
| Yeni sürüm çıkmadı | `Cargo.toml` sürümü artmamış ya da o sürümün etiketi zaten var |
| YouTube "robot değilim" diyor | Sunucu IP'lerinde olağandır. Aşmaya çalışma, bir süre sonra düzelir; uygulama öteki yola geçer |
