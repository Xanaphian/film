// Spor: takımların fikstürü, canlı skorlar ve sonuçlar; Türkiye'deki resmi yayıncı.

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:url_launcher/url_launcher.dart';

import '../modeller.dart';
import '../ortak.dart';
import '../servis.dart';
import '../tema.dart';

class SporSayfasi extends StatefulWidget {
  const SporSayfasi({super.key});
  @override
  State<SporSayfasi> createState() => _SporSayfasiState();
}

class _SporSayfasiState extends State<SporSayfasi> {
  int _takim = 0;
  List<Mac>? _maclar;
  String? _hata;
  Timer? _canliYenile;

  @override
  void initState() {
    super.initState();
    _yukle();
  }

  @override
  void dispose() {
    _canliYenile?.cancel();
    super.dispose();
  }

  Future<void> _yukle({bool sessiz = false}) async {
    final idx = _takim;
    if (!sessiz) {
      setState(() {
        _maclar = null;
        _hata = null;
      });
    }
    try {
      final m = await maclar(idx);
      if (!mounted || idx != _takim) return;
      setState(() => _maclar = m);
      _sonraYenile(m);
    } catch (e) {
      if (!mounted || idx != _takim) return;
      if (!sessiz) setState(() => _hata = e.toString());
      // bir kez alınamadı diye canlı skor donup kalmasın
      _sonraYenile(_maclar ?? const []);
    }
  }

  /// Canlı maç varken 30 sn'de, başlamak üzereyken dakikada bir yenilenir
  void _sonraYenile(List<Mac> m) {
    _canliYenile?.cancel();
    final simdi = DateTime.now().millisecondsSinceEpoch ~/ 1000;
    final canli = m.any((x) => x.canli);
    if (!canli && !m.any((x) => !x.bitti && (x.baslangic - simdi).abs() < 15 * 60)) return;
    _canliYenile = Timer(Duration(seconds: canli ? 30 : 60), () => _yukle(sessiz: true));
  }

  static const _gunler = ['Pazartesi', 'Salı', 'Çarşamba', 'Perşembe', 'Cuma', 'Cumartesi', 'Pazar'];
  static const _aylar = ['Ocak', 'Şubat', 'Mart', 'Nisan', 'Mayıs', 'Haziran', 'Temmuz', 'Ağustos', 'Eylül', 'Ekim', 'Kasım', 'Aralık'];

  /// Türkiye saati (sabit UTC+3)
  (String, String) _tarih(int ts) {
    final t = DateTime.fromMillisecondsSinceEpoch(ts * 1000, isUtc: true).add(const Duration(hours: 3));
    final saat = '${t.hour.toString().padLeft(2, '0')}:${t.minute.toString().padLeft(2, '0')}';
    return ('${t.day} ${_aylar[t.month - 1]} ${_gunler[t.weekday - 1]}', saat);
  }

  @override
  Widget build(BuildContext context) {
    final m = _maclar;
    final simdi = DateTime.now().millisecondsSinceEpoch ~/ 1000;
    final canli = m?.where((x) => x.canli).toList() ?? [];
    final yaklasan = m?.where((x) => !x.canli && !x.bitti && x.baslangic >= simdi - 3 * 3600).toList() ?? [];
    final sonuclar = (m?.where((x) => x.bitti).toList() ?? []).reversed.toList();
    return Scaffold(
      body: SafeArea(
        bottom: false,
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          const Padding(
            padding: EdgeInsets.fromLTRB(16, 14, 16, 8),
            child: Text('Spor', style: TextStyle(fontSize: 24, fontWeight: FontWeight.w800)),
          ),
          SizedBox(
            height: 96,
            child: ListView.separated(
              scrollDirection: Axis.horizontal,
              padding: const EdgeInsets.symmetric(horizontal: 16),
              itemCount: takimlar.length,
              separatorBuilder: (_, __) => const SizedBox(width: 8),
              itemBuilder: (_, i) {
                final t = takimlar[i];
                final sec = i == _takim;
                return InkWell(
                  borderRadius: BorderRadius.circular(12),
                  onTap: () {
                    setState(() => _takim = i);
                    _yukle();
                  },
                  child: Container(
                    width: 92,
                    padding: const EdgeInsets.all(8),
                    decoration: BoxDecoration(
                      color: sec ? R.yuzey3 : R.yuzey,
                      borderRadius: BorderRadius.circular(12),
                      border: Border.all(color: sec ? R.soluk : R.kenar),
                    ),
                    child: Column(children: [
                      Resim(t.arma, en: 40, boy: 40, fit: BoxFit.contain, yedek: const Icon(Icons.shield, color: R.silik)),
                      const SizedBox(height: 6),
                      Text(t.ad,
                          maxLines: 2,
                          textAlign: TextAlign.center,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(fontSize: 11, height: 1.1)),
                    ]),
                  ),
                );
              },
            ),
          ),
          Expanded(
            child: _hata != null
                ? HataGorunumu(_hata!, tekrar: _yukle)
                : m == null
                    ? const Yukleniyor()
                    : RefreshIndicator(
                        onRefresh: () => _yukle(sessiz: true),
                        child: ListView(padding: const EdgeInsets.only(bottom: 24), children: [
                          if (canli.isNotEmpty) ...[const Baslik('Canlı'), for (final x in canli) _kart(x)],
                          if (yaklasan.isNotEmpty) ...[const Baslik('Yaklaşan maçlar'), for (final x in yaklasan.take(15)) _kart(x)],
                          if (sonuclar.isNotEmpty) ...[const Baslik('Sonuçlar'), for (final x in sonuclar.take(15)) _kart(x)],
                          if (m.isEmpty) const Padding(padding: EdgeInsets.all(32), child: HataGorunumu('Maç bulunamadı')),
                        ]),
                      ),
          ),
        ]),
      ),
    );
  }

  Widget _taraf(Taraf t, bool sag) {
    final yazi = Text(t.ad,
        maxLines: 2,
        overflow: TextOverflow.ellipsis,
        textAlign: sag ? TextAlign.right : TextAlign.left,
        style: TextStyle(fontWeight: t.kazandi ? FontWeight.w800 : FontWeight.w500, fontSize: 14));
    final arma = Resim(t.arma, en: 30, boy: 30, fit: BoxFit.contain, yedek: const SizedBox(width: 30));
    return Expanded(
      child: Row(
        mainAxisAlignment: sag ? MainAxisAlignment.end : MainAxisAlignment.start,
        children: sag
            ? [Flexible(child: yazi), const SizedBox(width: 8), arma]
            : [arma, const SizedBox(width: 8), Flexible(child: yazi)],
      ),
    );
  }

  Widget _kart(Mac x) {
    final (gun, saat) = _tarih(x.baslangic);
    final yy = yayinci(x.yarisma);
    final orta = (x.canli || x.bitti)
        ? Text('${x.ev.skor ?? '-'} - ${x.dep.skor ?? '-'}',
            style: const TextStyle(fontSize: 20, fontWeight: FontWeight.w800))
        : Text(saat, style: const TextStyle(fontSize: 18, fontWeight: FontWeight.w700));
    return Container(
      margin: const EdgeInsets.fromLTRB(16, 0, 16, 10),
      padding: const EdgeInsets.all(14),
      decoration: BoxDecoration(color: R.yuzey, borderRadius: BorderRadius.circular(14), border: Border.all(color: R.kenar)),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Row(children: [
          Expanded(
            child: Text('${x.yarisma} · $gun',
                maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(color: R.soluk, fontSize: 12)),
          ),
          if (x.canli)
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
              decoration: BoxDecoration(color: R.tehlike, borderRadius: BorderRadius.circular(6)),
              child: Text(x.detay.isEmpty ? 'CANLI' : 'CANLI · ${x.detay}',
                  style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w700, color: Colors.white)),
            )
          else if (x.bitti && x.detay.isNotEmpty)
            Text(x.detay, style: const TextStyle(color: R.silik, fontSize: 12)),
        ]),
        const SizedBox(height: 10),
        Row(children: [
          _taraf(x.ev, false),
          Padding(padding: const EdgeInsets.symmetric(horizontal: 12), child: orta),
          _taraf(x.dep, true),
        ]),
        if (!x.bitti && yy != null) ...[
          const SizedBox(height: 10),
          InkWell(
            onTap: yy.$2 == null ? null : () => launchUrl(Uri.parse(yy.$2!), mode: LaunchMode.externalApplication),
            child: Row(children: [
              const Icon(Icons.live_tv, size: 16, color: R.hazirFg),
              const SizedBox(width: 6),
              Expanded(child: Text(yy.$1, style: const TextStyle(color: R.hazirFg, fontSize: 12.5))),
              if (yy.$2 != null) const Icon(Icons.open_in_new, size: 15, color: R.hazirFg),
            ]),
          ),
        ],
        if (x.yer != null && !x.bitti) ...[
          const SizedBox(height: 4),
          Text(x.yer!, style: const TextStyle(color: R.silik, fontSize: 11.5)),
        ],
      ]),
    );
  }
}
