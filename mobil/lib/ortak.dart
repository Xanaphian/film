// Ortak parçalar: resim, poster kartı, poster satırı, hata/yükleniyor görünümü.

import 'package:flutter/material.dart';

import 'api.dart' show sunucu;
import 'modeller.dart';
import 'tema.dart';

/// Tablet (geniş) yerleşim eşiği.
bool genis(BuildContext c) => MediaQuery.sizeOf(c).width >= 720;

/// Ekran genişliğine göre afiş genişliği: telefonda yaklaşık 3,3 afiş görünür.
double posterGenisligi(BuildContext c) {
  final w = MediaQuery.sizeOf(c).width;
  if (w >= 1100) return 170;
  if (w >= 720) return 150;
  return ((w - 32 - 20) / 3.3).clamp(100.0, 132.0);
}

void bildir(BuildContext c, String mesaj, {bool hata = false}) {
  ScaffoldMessenger.of(c)
    ..hideCurrentSnackBar()
    ..showSnackBar(SnackBar(
      content: Text(mesaj, style: TextStyle(color: hata ? R.tehlike : R.metin)),
      duration: const Duration(seconds: 3),
    ));
}

class Resim extends StatelessWidget {
  final String? url;
  final BoxFit fit;
  final double? en, boy;
  final Widget? yedek;
  const Resim(this.url, {super.key, this.fit = BoxFit.cover, this.en, this.boy, this.yedek});

  @override
  Widget build(BuildContext context) {
    final y = yedek ?? Container(color: R.yuzey2);
    if (url == null || url!.isEmpty) return SizedBox(width: en, height: boy, child: y);
    final dpr = MediaQuery.devicePixelRatioOf(context);
    return LayoutBuilder(builder: (_, k) {
      // Resim ekrandaki boyutunda çözülür: tam boy (ör. 3840 px) arka planlar
      // bellekte büyük yer tutup kaydırmayı takılttırıyordu.
      final w = en ?? (k.maxWidth.isFinite ? k.maxWidth : 600.0);
      final h = boy ?? (k.maxHeight.isFinite ? k.maxHeight : 0.0);
      var hedef = w;
      if (fit == BoxFit.cover && h > 0) hedef = w > h * 16 / 9 ? w : h * 16 / 9; // geniş resim yüksekliği doldurur
      final cw = (hedef * dpr).round().clamp(64, 2048);
      var adres = kucuk(url!, hedef * dpr);
      // tasarım önizlemesi (tarayıcı): resimler yerel vekilden
      if (const bool.fromEnvironment('ONIZLEME')) adres = '$sunucu/resim?u=${Uri.encodeComponent(adres)}';
      return Image.network(
        adres,
        fit: fit,
        width: en,
        height: boy,
        cacheWidth: cw,
        gaplessPlayback: true,
        filterQuality: FilterQuality.medium,
        errorBuilder: (_, __, ___) => SizedBox(width: en, height: boy, child: y),
        frameBuilder: (_, child, kare, hemen) =>
            hemen || kare != null ? child : SizedBox(width: en, height: boy, child: y),
      );
    });
  }
}

/// TMDB resimlerinde gereğinden büyük boyutu (original) ekrana yeten boya indirir.
String kucuk(String url, double piksel) {
  final m = RegExp(r'(image\.tmdb\.org/t/p/)(original|w\d+)/').firstMatch(url);
  if (m == null) return url;
  const boylar = [92, 154, 185, 342, 500, 780, 1280];
  final b = boylar.firstWhere((x) => x >= piksel, orElse: () => 0);
  final yeni = b == 0 ? 'original' : 'w$b';
  final eski = m.group(2)!;
  // yalnız küçült: daha büyük boy istenmez
  if (eski != 'original' && (b == 0 || b > int.parse(eski.substring(1)))) return url;
  return url.replaceFirst('${m.group(1)}$eski/', '${m.group(1)}$yeni/');
}

class PosterKart extends StatelessWidget {
  final Onizleme p;
  final double en;
  final VoidCallback onTap;
  const PosterKart(this.p, {super.key, required this.en, required this.onTap});

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      width: en,
      child: InkWell(
        borderRadius: BorderRadius.circular(10),
        onTap: onTap,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            ClipRRect(
              borderRadius: BorderRadius.circular(10),
              child: AspectRatio(
                aspectRatio: 2 / 3,
                child: Stack(fit: StackFit.expand, children: [
                  Resim(
                    p.poster,
                    yedek: Container(
                      color: R.yuzey2,
                      alignment: Alignment.center,
                      padding: const EdgeInsets.all(8),
                      child: Text(p.ad,
                          textAlign: TextAlign.center, style: const TextStyle(color: R.soluk, fontSize: 13)),
                    ),
                  ),
                  if (p.puan != null && p.puan!.isNotEmpty)
                    Positioned(
                      top: 6,
                      left: 6,
                      child: Container(
                        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
                        decoration: BoxDecoration(color: const Color(0xCC0A0A0C), borderRadius: BorderRadius.circular(6)),
                        child: Row(mainAxisSize: MainAxisSize.min, children: [
                          const Icon(Icons.star_rounded, size: 12, color: R.yildiz),
                          const SizedBox(width: 2),
                          Text(p.puan!, style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w700)),
                        ]),
                      ),
                    ),
                ]),
              ),
            ),
            const SizedBox(height: 6),
            Text(p.ad, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 13, fontWeight: FontWeight.w600)),
            if (p.yil != null)
              Text(p.yil!, maxLines: 1, style: const TextStyle(fontSize: 11.5, color: R.silik)),
          ],
        ),
      ),
    );
  }
}

class Baslik extends StatelessWidget {
  final String metin;
  final Widget? sag;
  const Baslik(this.metin, {super.key, this.sag});
  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.fromLTRB(16, 18, 8, 10),
        child: Row(children: [
          Expanded(child: Text(metin, style: const TextStyle(fontSize: 18, fontWeight: FontWeight.w700))),
          if (sag != null) sag!,
        ]),
      );
}

/// Yatay kaydırılan poster satırı (yüklenirken iskelet gösterir).
class PosterSatiri extends StatelessWidget {
  final String baslik;
  final List<Onizleme>? ogeler;
  final String? hata;
  final void Function(Onizleme) ac;
  final VoidCallback? tumu;
  const PosterSatiri({super.key, required this.baslik, required this.ogeler, this.hata, required this.ac, this.tumu});

  @override
  Widget build(BuildContext context) {
    final en = posterGenisligi(context);
    final boy = en * 1.5 + 44;
    if (ogeler != null && ogeler!.isEmpty && hata == null) return const SizedBox.shrink();
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      Baslik(baslik,
          sag: tumu == null
              ? null
              : TextButton(onPressed: tumu, child: const Text('Tümünü gör ›', style: TextStyle(color: R.soluk)))),
      SizedBox(
        height: boy,
        child: hata != null
            ? Padding(
                padding: const EdgeInsets.symmetric(horizontal: 16),
                child: Text(hata!, style: const TextStyle(color: R.tehlike)))
            : ListView.separated(
                scrollDirection: Axis.horizontal,
                padding: const EdgeInsets.symmetric(horizontal: 16),
                itemCount: ogeler?.length ?? 8,
                separatorBuilder: (_, __) => const SizedBox(width: 10),
                itemBuilder: (_, i) {
                  final o = ogeler;
                  if (o == null) {
                    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                      Container(
                        width: en,
                        height: en * 1.5,
                        decoration: BoxDecoration(color: R.yuzey2, borderRadius: BorderRadius.circular(10)),
                      ),
                    ]);
                  }
                  return PosterKart(o[i], en: en, onTap: () => ac(o[i]));
                },
              ),
      ),
    ]);
  }
}

class Yukleniyor extends StatelessWidget {
  final String? metin;
  const Yukleniyor({super.key, this.metin});
  @override
  Widget build(BuildContext context) => Center(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          const CircularProgressIndicator(strokeWidth: 2.5),
          if (metin != null) ...[
            const SizedBox(height: 14),
            Text(metin!, textAlign: TextAlign.center, style: const TextStyle(color: R.soluk)),
          ],
        ]),
      );
}

class HataGorunumu extends StatelessWidget {
  final String mesaj;
  final VoidCallback? tekrar;
  const HataGorunumu(this.mesaj, {super.key, this.tekrar});
  @override
  Widget build(BuildContext context) => Center(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            const Icon(Icons.error_outline, color: R.tehlike, size: 36),
            const SizedBox(height: 12),
            Text(mesaj, textAlign: TextAlign.center, style: const TextStyle(color: R.soluk)),
            if (tekrar != null) ...[
              const SizedBox(height: 16),
              OutlinedButton(onPressed: tekrar, child: const Text('Tekrar dene')),
            ],
          ]),
        ),
      );
}

class Logo extends StatelessWidget {
  final double boy;
  const Logo({super.key, this.boy = 36});
  @override
  Widget build(BuildContext context) => Image.asset('assets/logo.png', height: boy, width: boy);
}
