// İndirilenler sekmesi ve indirme düğmeleri. İndirilen filmler ve bölümler
// internetsiz oynatılır; toplam kapladığı yer üstte görünür.

import 'package:flutter/material.dart';

import '../indirmeler.dart';
import '../modeller.dart';
import '../ortak.dart';
import '../tema.dart';
import 'oynat.dart';

String _mb(int bayt) {
  if (bayt <= 0) return '0 MB';
  final mb = bayt / (1024 * 1024);
  if (mb >= 1024) return '${(mb / 1024).toStringAsFixed(1).replaceAll('.', ',')} GB';
  return '${mb.round()} MB';
}

/// İndirmeden önce: kalite ve yaklaşık boyut. Onaylanırsa sıraya ekler.
Future<void> indirmeOnayi(BuildContext context, List<(Hedef, String)> hedefler, Onizleme p, int dakika) async {
  var kalite = Indirmeler.i.kalite;
  final tamam = await showModalBottomSheet<bool>(
    context: context,
    useRootNavigator: true,
    constraints: const BoxConstraints(maxWidth: 560),
    shape: const RoundedRectangleBorder(borderRadius: BorderRadius.vertical(top: Radius.circular(18))),
    builder: (c) => StatefulBuilder(builder: (c, yenile) {
      final toplam = tahminiBoyut(dakika * hedefler.length, kalite);
      final baslik = hedefler.length == 1 ? hedefler.first.$1.etiket : '${p.ad} · ${hedefler.length} bölüm';
      return SafeArea(
        child: Padding(
          padding: const EdgeInsets.fromLTRB(20, 18, 20, 12),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
            Text(baslik, maxLines: 2, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 17, fontWeight: FontWeight.w700)),
            const SizedBox(height: 14),
            const Text('Kalite', style: TextStyle(color: R.soluk, fontSize: 13)),
            const SizedBox(height: 8),
            SegmentedButton<String>(
              segments: [
                for (final e in kaliteAdlari.entries) ButtonSegment(value: e.key, label: Text(e.value)),
              ],
              selected: {kalite},
              showSelectedIcon: false,
              onSelectionChanged: (s) => yenile(() => kalite = s.first),
            ),
            const SizedBox(height: 14),
            Row(children: [
              const Icon(Icons.sd_storage_outlined, size: 20, color: R.soluk),
              const SizedBox(width: 8),
              Text('Telefonda yaklaşık ${_mb(toplam)} yer kaplar', style: const TextStyle(fontSize: 14.5)),
            ]),
            const SizedBox(height: 6),
            const Text(
              'Video sunucuda telefona göre sıkıştırılır (orijinalinin onda biri kadar). '
              'İndirme uygulama açıkken sürer; izlediğin bölüm kendiliğinden silinir.',
              style: TextStyle(color: R.soluk, fontSize: 12.5, height: 1.4),
            ),
            const SizedBox(height: 16),
            SizedBox(
              width: double.infinity,
              child: FilledButton.icon(
                onPressed: () => Navigator.pop(c, true),
                icon: const Icon(Icons.download),
                label: const Text('İndir'),
              ),
            ),
          ]),
        ),
      );
    }),
  );
  if (tamam != true) return;
  if (kalite != Indirmeler.i.kalite) await Indirmeler.i.ayarla(kalite: kalite);
  for (final (h, ad) in hedefler) {
    Indirmeler.i.ekle(h, p, bolumAdi: ad, kalite: kalite);
  }
  if (context.mounted) bildir(context, hedefler.length == 1 ? 'İndirme sıraya eklendi · İndirilenler' : '${hedefler.length} bölüm sıraya eklendi');
}

/// Bölüm satırındaki küçük indirme düğmesi: indir / ilerleme / indirildi.
class IndirDugmesi extends StatelessWidget {
  final Hedef hedef;
  final VoidCallback indir;
  const IndirDugmesi({super.key, required this.hedef, required this.indir});

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: Indirmeler.i,
        builder: (c, _) {
          final d = Indirmeler.i.bul(hedef.anahtar);
          if (d == null) {
            return IconButton(tooltip: 'İndir', onPressed: indir, icon: const Icon(Icons.download_outlined, color: R.soluk));
          }
          if (d.bitti) {
            return IconButton(
              tooltip: 'İndirildi',
              onPressed: () => indirileniOynat(context, d),
              icon: const Icon(Icons.download_done, color: R.hazirFg),
            );
          }
          if (d.durum == IndirmeDurumu.hata) {
            return IconButton(
              tooltip: 'Tekrar dene',
              onPressed: () => Indirmeler.i.tekrarDene(d),
              icon: const Icon(Icons.error_outline, color: R.tehlike),
            );
          }
          return SizedBox(
            width: 48,
            height: 48,
            child: Center(
              child: SizedBox(
                width: 22,
                height: 22,
                child: CircularProgressIndicator(
                  strokeWidth: 2.5,
                  value: d.durum == IndirmeDurumu.iniyor && d.yuzde > 0 ? d.yuzde : null,
                  color: R.metin,
                  backgroundColor: R.kenar,
                ),
              ),
            ),
          );
        },
      );
}

class IndirilenlerSayfasi extends StatelessWidget {
  const IndirilenlerSayfasi({super.key});

  void _ayarlar(BuildContext context) {
    showModalBottomSheet(
      context: context,
      useRootNavigator: true,
      constraints: const BoxConstraints(maxWidth: 560),
      builder: (c) => ListenableBuilder(
        listenable: Indirmeler.i,
        builder: (c, _) => SafeArea(
          child: Padding(
            padding: const EdgeInsets.fromLTRB(20, 18, 20, 12),
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
              const Text('İndirme ayarları', style: TextStyle(fontSize: 17, fontWeight: FontWeight.w700)),
              const SizedBox(height: 14),
              const Text('Kalite', style: TextStyle(color: R.soluk, fontSize: 13)),
              const SizedBox(height: 8),
              SegmentedButton<String>(
                segments: [for (final e in kaliteAdlari.entries) ButtonSegment(value: e.key, label: Text(e.value))],
                selected: {Indirmeler.i.kalite},
                showSelectedIcon: false,
                onSelectionChanged: (s) => Indirmeler.i.ayarla(kalite: s.first),
              ),
              const SizedBox(height: 6),
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                title: const Text('İzlediğim bölümü sil'),
                subtitle: const Text('Sonuna kadar izlenen film ve bölümler telefondan kendiliğinden silinir'),
                value: Indirmeler.i.izleninceSil,
                onChanged: (v) => Indirmeler.i.ayarla(izleninceSil: v),
              ),
            ]),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        title: const Text('İndirilenler'),
        actions: [IconButton(tooltip: 'Ayarlar', onPressed: () => _ayarlar(context), icon: const Icon(Icons.tune))],
      ),
      body: ListenableBuilder(
        listenable: Indirmeler.i,
        builder: (context, _) {
          final liste = Indirmeler.i.liste;
          if (liste.isEmpty) {
            return const Center(
              child: Padding(
                padding: EdgeInsets.all(32),
                child: Column(mainAxisSize: MainAxisSize.min, children: [
                  Icon(Icons.download_for_offline_outlined, size: 56, color: R.soluk),
                  SizedBox(height: 14),
                  Text('Henüz indirme yok', style: TextStyle(fontSize: 17, fontWeight: FontWeight.w700)),
                  SizedBox(height: 8),
                  Text(
                    'Bir filmin ya da bölümün yanındaki indirme düğmesine bas; internet olmadan da izlersin.',
                    textAlign: TextAlign.center,
                    style: TextStyle(color: R.soluk, height: 1.4),
                  ),
                ]),
              ),
            );
          }
          // diziler bir başlık altında, sonra filmler; en yeni en üstte
          final gruplar = <String, List<Indirme>>{};
          for (final d in liste.reversed) {
            gruplar.putIfAbsent(d.kayit.metaId.isEmpty ? d.id : d.kayit.metaId, () => []).add(d);
          }
          final suren = liste.where((d) => !d.bitti && d.durum != IndirmeDurumu.hata).length;
          return ListView(
            padding: EdgeInsets.fromLTRB(genis(context) ? 24 : 12, 4, genis(context) ? 24 : 12, 24),
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(4, 0, 4, 12),
                child: Row(children: [
                  const Icon(Icons.sd_storage_outlined, size: 18, color: R.soluk),
                  const SizedBox(width: 8),
                  Text('Telefonda ${_mb(Indirmeler.i.toplamBoyut)} · ${liste.length} video',
                      style: const TextStyle(color: R.soluk, fontSize: 13.5)),
                  const Spacer(),
                  if (suren > 0) Text('$suren indiriliyor', style: const TextStyle(color: R.hazirFg, fontSize: 13)),
                ]),
              ),
              for (final g in gruplar.values) _Grup(g),
            ],
          );
        },
      ),
    );
  }
}

class _Grup extends StatelessWidget {
  final List<Indirme> l;
  const _Grup(this.l);

  @override
  Widget build(BuildContext context) {
    final ilk = l.first;
    final dizi = ilk.dizi;
    final sirali = [...l]..sort((a, b) => dizi
        ? (a.kayit.sezon! * 1000 + a.kayit.bolum!).compareTo(b.kayit.sezon! * 1000 + b.kayit.bolum!)
        : 0);
    return Container(
      margin: const EdgeInsets.only(bottom: 12),
      decoration: BoxDecoration(color: R.yuzey, borderRadius: BorderRadius.circular(14)),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        if (dizi)
          Padding(
            padding: const EdgeInsets.fromLTRB(14, 12, 14, 2),
            child: Row(children: [
              ClipRRect(borderRadius: BorderRadius.circular(6), child: Resim(ilk.kayit.poster, en: 34, boy: 50)),
              const SizedBox(width: 12),
              Expanded(
                child: Text(ilk.kayit.baslik,
                    maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 16, fontWeight: FontWeight.w700)),
              ),
              Text(_mb(l.fold(0, (t, d) => t + d.boyut)), style: const TextStyle(color: R.soluk, fontSize: 12.5)),
            ]),
          ),
        for (final d in sirali) _Satir(d, poster: !dizi),
      ]),
    );
  }
}

class _Satir extends StatelessWidget {
  final Indirme d;
  final bool poster;
  const _Satir(this.d, {required this.poster});

  String get _durum => switch (d.durum) {
        IndirmeDurumu.tamam => [
            _mb(d.boyut),
            d.kalite == '480' ? '480p' : '720p',
            if (d.kayit.sure > 0 && d.kayit.konum > 5) d.kayit.bitti ? 'İzlendi' : d.kayit.kalanEtiket.split(' · ').last,
          ].join(' · '),
        IndirmeDurumu.iniyor => 'İndiriliyor · %${(d.yuzde * 100).round()} · ${_mb(d.boyut)}',
        IndirmeDurumu.hazirlaniyor => (d.hata ?? 'Hazırlanıyor…').split('\n').first,
        IndirmeDurumu.sirada => d.hata ?? 'Sırada',
        IndirmeDurumu.hata => 'Olmadı: ${d.hata ?? 'bilinmeyen hata'}',
      };

  @override
  Widget build(BuildContext context) {
    final hata = d.durum == IndirmeDurumu.hata;
    return InkWell(
      borderRadius: BorderRadius.circular(14),
      onTap: d.bitti ? () => indirileniOynat(context, d) : (hata ? () => Indirmeler.i.tekrarDene(d) : null),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(14, 10, 4, 10),
        child: Row(children: [
          if (poster) ...[
            ClipRRect(borderRadius: BorderRadius.circular(6), child: Resim(d.kayit.poster, en: 46, boy: 69)),
            const SizedBox(width: 12),
          ],
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(d.baslik, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 14.5)),
              const SizedBox(height: 3),
              Text(_durum,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: hata ? R.tehlike : R.soluk, fontSize: 12.5)),
              if (d.suruyor) ...[
                const SizedBox(height: 6),
                LinearProgressIndicator(
                  value: d.durum == IndirmeDurumu.iniyor && d.yuzde > 0 ? d.yuzde : null,
                  minHeight: 3,
                  color: R.metin,
                  backgroundColor: R.kenar,
                ),
              ] else if (d.bitti && d.kayit.sure > 0 && d.kayit.konum > 5) ...[
                const SizedBox(height: 6),
                LinearProgressIndicator(value: d.kayit.ilerleme, minHeight: 3, color: R.metin, backgroundColor: R.kenar),
              ],
            ]),
          ),
          if (d.bitti)
            IconButton(onPressed: () => indirileniOynat(context, d), icon: const Icon(Icons.play_circle_fill, size: 34)),
          PopupMenuButton<String>(
            icon: const Icon(Icons.more_vert, color: R.soluk),
            onSelected: (s) {
              if (s == 'sil') Indirmeler.i.sil(d.id);
              if (s == 'tekrar') Indirmeler.i.tekrarDene(d);
            },
            itemBuilder: (_) => [
              if (hata) const PopupMenuItem(value: 'tekrar', child: Text('Tekrar dene')),
              PopupMenuItem(value: 'sil', child: Text(d.bitti || hata ? 'Sil' : 'İptal et')),
            ],
          ),
        ]),
      ),
    );
  }
}
