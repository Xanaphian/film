# Watch Naphian Android: APK'yı indir ve telefona kur

Uygulama bilgisayarında derlenmez, GitHub Actions'ta derlenir. Telefon ve
tablet için aynı APK kullanılır.

## 1. APK'yı indir

1. Tarayıcıda şu sayfayı aç (GitHub'a giriş yapmış olman gerekir):
   https://github.com/Xanaphian/film/actions/workflows/mobil.yml
2. Listede en üstteki **yeşil tikli** çalıştırmaya tıkla.
3. Sayfanın en altındaki **Artifacts** bölümünde **WatchNaphian-android**'e
   tıkla. Bir `.zip` dosyası iner.
4. Zip'i aç. İçinde üç APK var:
   - `WatchNaphian-arm64-v8a.apk`: **bunu kullan.** 2017 sonrası neredeyse
     bütün telefon ve tabletler için.
   - `WatchNaphian-armeabi-v7a.apk`: yalnızca çok eski 32 bit cihazlar için.
   - `WatchNaphian-x86_64.apk`: Android emülatörü ya da Chromebook için.

## 2. Telefona aktar

Şu yollardan biri:

- Telefonu USB kabloyla bilgisayara bağla, telefonda "Dosya aktarımı"nı seç,
  APK'yı telefonun **İndirilenler (Download)** klasörüne kopyala.
- Ya da APK'yı kendine e-postayla, Telegram'la veya Google Drive'la gönder ve
  telefonda indir.

## 3. Kur

1. Telefonda **Dosyalar** uygulamasını aç, **İndirilenler**'e gir.
2. `WatchNaphian-arm64-v8a.apk`'ya dokun.
3. "Bu kaynaktan uygulama yüklenmesine izin verilmiyor" uyarısı çıkarsa:
   **Ayarlar**'a dokun, **Bu kaynağa izin ver**'i aç, geri dön.
4. **Yükle**'ye dokun.
5. Play Protect "tanınmayan uygulama" uyarısı verirse **Yine de yükle**'yi seç.
   Uygulama Play Store'da olmadığı için bu uyarı normaldir.
6. **Aç**'a dokun.

## 4. İlk açılış

1. **Giriş şifresi**'ni yaz (masaüstündekiyle aynı).
2. **Giriş yap**: masaüstündeki kullanıcı adın ve şifren. Hesabın yoksa
   **Hesap oluştur**.
3. Profilini seç. Bu kadar.

İzleme geçmişi masaüstüyle ortaktır. Bilgisayarda yarım bıraktığın film
telefonda "Kaldığın yerden devam et" satırında çıkar.

## Güncelleme

Yeni APK'yı aynı şekilde indirip kur. Uygulama silinmeden üstüne kurulur.

Bir kez "Uygulama yüklenmedi" hatası alırsan eski sürümü sil, yenisini kur.
Bu yalnızca imza anahtarı değiştiğinde olur (ör. aşağıdaki imza anahtarı
ilk kez eklendiğinde).

---

## (Bir kerelik) İmza anahtarını GitHub'a ekle

Anahtar eklenmezse APK "hata ayıklama" anahtarıyla imzalanır. Kurulur ve
çalışır, ama her güncellemede aynı anahtarın kullanılması için kendi
anahtarını eklemen iyi olur. Anahtar yalnızca sende ve GitHub'ın gizli
alanında durur, kimse göremez.

PowerShell'de sırayla çalıştır. `SIFRE` yerine kendi seçtiğin bir şifre yaz
(en az 6 karakter) ve bu şifreyi bir yere not et.

1. Anahtarı oluştur (Masaüstü'ne `naphian.p12` yazar):

```powershell
& "C:\Program Files\Git\usr\bin\openssl.exe" req -x509 -newkey rsa:4096 -sha256 -days 10000 -nodes -subj "/CN=Watch Naphian" -keyout "$env:USERPROFILE\Desktop\naphian.key" -out "$env:USERPROFILE\Desktop\naphian.crt"
```

```powershell
& "C:\Program Files\Git\usr\bin\openssl.exe" pkcs12 -export -name naphian -inkey "$env:USERPROFILE\Desktop\naphian.key" -in "$env:USERPROFILE\Desktop\naphian.crt" -out "$env:USERPROFILE\Desktop\naphian.p12" -passout pass:SIFRE
```

2. Anahtarı panoya kopyala:

```powershell
[Convert]::ToBase64String([IO.File]::ReadAllBytes("$env:USERPROFILE\Desktop\naphian.p12")) | Set-Clipboard
```

3. Tarayıcıda aç:
   https://github.com/Xanaphian/film/settings/secrets/actions
   ve **New repository secret** ile şu dördünü ekle:

   | Name | Secret |
   |---|---|
   | `ANDROID_KEYSTORE_BASE64` | panodaki metni yapıştır (Ctrl+V) |
   | `ANDROID_KEYSTORE_PASSWORD` | SIFRE |
   | `ANDROID_KEY_PASSWORD` | SIFRE |
   | `ANDROID_KEY_ALIAS` | `naphian` |

4. `naphian.p12` dosyasını güvenli bir yere (ör. USB bellek) yedekle, sonra
   Masaüstü'ndeki `naphian.key`, `naphian.crt` ve `naphian.p12` dosyalarını
   sil. Bu dosya kaybolursa bir sonraki güncellemede uygulamayı silip yeniden
   kurman gerekir.

5. https://github.com/Xanaphian/film/actions/workflows/mobil.yml sayfasında
   **Run workflow** → **Run workflow** ile yeniden derlet. Yeni APK artık
   senin anahtarınla imzalı.

---

## Geliştirici notu

- Kod: `mobil/lib/`. Ekranlar `mobil/lib/ekranlar/` altında.
- Android iskeleti (gradle, MainActivity) CI'da `flutter create` ile üretilir;
  repoda yalnızca `android/app/src/main/AndroidManifest.xml` tutulur.
- Oynatıcı: `media_kit` (libmpv). MKV, HEVC, DTS ve AC3 oynatır, harici
  altyazı ve ayrı ses izi alır.
- Bütün iş sunucuda (https://film.xanaphian.com); uygulamada API anahtarı yoktur.
