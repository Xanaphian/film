# Watch Naphian: iPhone'a kur

Uygulama App Store'da değil. Telefona önce **SideStore** kurulur, Watch Naphian
onun içinden, kendi ücretsiz Apple kimliğinle kurulur ve yenilenir.

Önce iOS sürümüne bak (**Ayarlar > Genel > Hakkında**):

| iOS | Yol |
|---|---|
| 27 ve üstü | **A**: yalnız telefonla |
| 15 – 26 | **B**: ilk kurulumda bir kez bilgisayar |

> Apple kimliği şifreni yazacağın programları yalnız kendi adreslerinden indir:
> **sideinstaller.net** ve **iloader.app**. `sideinstaller.com` sahtedir.
> İstersen bu iş için ayrı bir Apple kimliği aç.

## A. Yalnız telefonla (iOS 27 ve üstü)

1. App Store'dan **WireGuard** ve **a-Shell mini**'yi kur. Wi-Fi'ye bağlan.
2. Safari'de https://sideinstaller.net/install.html sayfasını aç, **Loopback.conf**'u indir.
3. WireGuard'da **+ > Create from file or archive** ile bu dosyayı seç, **Loopback**'i aç.
4. a-Shell mini'yi aç, sayfadaki komutu yapıştır, Return'e bas:

   ```sh
   curl -fsSL https://raw.githubusercontent.com/FrizzleM/siboot/main/ashell/install.sh | sh
   ```

5. Açılan sayfada yerel ağ iznini ver, **SideInstaller**'ı seç, **Install**'a dokun.
6. **Start pairing**'e dokun. **Ayarlar > Gizlilik ve Güvenlik > Geliştirici Modu**'nu
   aç (telefon yeniden başlarsa Loopback'i açıp a-Shell'e `siboot` yaz). Aynı sayfanın
   en altında **Pair with siboot**'a dokun, telefon şifreni ve ekrandaki 6 haneli kodu gir.
7. a-Shell'e dön, Apple kimliğinle giriş yap. Kurulum bitene kadar a-Shell açık kalsın.
8. **Ayarlar > Genel > VPN ve Aygıt Yönetimi**: Apple kimliğine dokun, **Güven**.
9. **SideInstaller**'ı aç (Loopback açık), giriş yap, **Install SideStore**'a dokun.

"C. SideStore'u hazırla" ile devam et.

## B. Bir kez bilgisayarla (iOS 15 – 26)

1. Telefona App Store'dan **WireGuard**'ı kur; A'nın 2. ve 3. adımındaki gibi Loopback'i ekle.
   (Telefonunda LocalDevVPN zaten varsa onu kullan. App Store'dan kaldırıldı.)
2. Windows'a **iTunes**'u ve https://iloader.app adresinden **iloader**'ı kur.
3. Telefonu kabloyla bağla, **Güven**'e dokun.
4. iloader'da Apple kimliğinle giriş yap, telefonunu seç, **Install SideStore (Stable)**.
5. Telefonda **Ayarlar > Genel > VPN ve Aygıt Yönetimi**: Apple kimliğine dokun, **Güven**.
6. iOS 16 ve üstünde **Ayarlar > Gizlilik ve Güvenlik > Geliştirici Modu**'nu aç.

## C. SideStore'u hazırla (bir kez)

1. **SideStore**'u aç, aynı Apple kimliğiyle giriş yap.
2. SideStore ayarlarında **EMProxy (WireGuard) Server**'ı aç, WireGuard'da Loopback açık olsun.
   (LocalDevVPN kullanıyorsan bu ayar gerekmez.)
3. **My Apps**'te SideStore'un yanındaki **7 DAYS** düğmesine dokun. Sertifika sorusuna
   **Evet** de. Bu ilk yenileme bitmeden başka uygulama kurma.

## D. Watch Naphian'ı kur

1. SideStore'da **Sources > +** ile şu adresi ekle:

   ```
   https://github.com/Xanaphian/film/releases/latest/download/sidestore.json
   ```

2. **Watch Naphian**'ı aç, **Free** (ya da **Get**) düğmesine dokun.
3. Uygulamada giriş şifresini yaz, hesabına gir.

Yeni sürüm çıkınca SideStore'da **Update** görünür. Üstüne kurulur, girişin ve
indirdiklerin kalır.

## 7 gün sınırı

Ücretsiz Apple kimliğiyle kurulan uygulama **7 gün** çalışır. Süre dolmadan:
Wi-Fi'ye bağlan, WireGuard'da Loopback'i aç, SideStore'da **My Apps > Refresh All**.
Bilgisayar gerekmez. SideStore'un kendisi de yenilenmeli; süresi dolup açılmazsa
A ya da B'deki SideStore kurulumunu tekrarla. Uygulamaları silme.

## Bilinmesi gerekenler

- Ücretsiz Apple kimliğiyle aynı anda **en çok 3** uygulama kurulu olur. SideStore ve
  SideInstaller de sayılır; yer gerekirse SideInstaller'ı sil.
- Uçak modunda WireGuard çalışmaz, yenileme yapılamaz.
- iOS güncellemesinden sonra yenileme hata verirse eşleştirme dosyası eskimiştir:
  iOS 27'de SideInstaller'dan, eskilerde iloader'ın **Manage Pairing File** bölümünden yenile.
- İndirme sürerken uygulama açık kalmalı. iPhone arkaya atılan uygulamayı durdurur.
- iPhone dosyası ve SideStore kaynağı `.github/workflows/ios.yml` ile derlenir.
