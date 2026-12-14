# Watch Naphian: iPhone'a kur

Uygulama App Store'da değil. Dosyayı (`WatchNaphian-….ipa`) bilgisayardan,
kendi Apple kimliğinle imzalayıp telefona yüklersin. Windows yeter, Mac gerekmez.

## 1. Bilgisayarı hazırla (bir kez)

1. Apple'ın sitesinden **iTunes** ve **iCloud**'u kur. Microsoft Store'daki
   sürümler olmaz. Store sürümü yüklüyse önce onu kaldır.
2. https://sideloadly.io adresinden **Sideloadly**'yi indirip kur.

## 2. Yükle

1. iPhone'u kabloyla bağla, telefonda **Güven**'e dokun.
2. Sideloadly'yi aç, `.ipa` dosyasını pencereye sürükle.
3. **Apple ID** kutusuna Apple kimliğini yaz, **Start**'a bas. Şifreni ve
   telefona gelen kodu sorar.

## 3. Telefonda izin ver (ilk kurulumda)

1. **Ayarlar > Genel > VPN ve Aygıt Yönetimi**: Apple kimliğine dokun, **Güven**.
2. **Ayarlar > Gizlilik ve Güvenlik > Geliştirici Modu**: aç. Telefon yeniden
   başlar, açılınca onayla.

## 7 gün sınırı

Ücretsiz Apple kimliğiyle kurulan uygulama **7 gün** çalışır, sonra açılmaz.
Sideloadly'de otomatik yenileme açıksa, bilgisayar açıkken ve telefon aynı
Wi-Fi'deyken kendisi yeniler. Olmazsa 2. adımı tekrarla. Uygulamayı silme:
üstüne kurulunca girişin ve indirdiklerin kalır.

Ücretli Apple Geliştirici hesabıyla (yılda 99 dolar) süre 1 yıldır.

## Bilinmesi gerekenler

- İndirme sürerken uygulama açık kalmalı. iPhone arkaya atılan uygulamayı durdurur.
- iPhone dosyası `.github/workflows/ios.yml` ile derlenir.
