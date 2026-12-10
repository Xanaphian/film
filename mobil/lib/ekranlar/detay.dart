// Film/dizi detayı: bilgiler, sezon ve bölümler, oyuncular; "İzle" ile kaynak listesi.

import 'package:flutter/material.dart';

import '../modeller.dart';
import '../ortak.dart';
import '../servis.dart';
import '../tema.dart';
import 'oynat.dart';

Future<void> detayAc(BuildContext c, Onizleme p) =>
    Navigator.of(c).push(MaterialPageRoute(builder: (_) => DetaySayfasi(p)));

class DetaySayfasi extends StatefulWidget {
  final Onizleme onizleme;
  const DetaySayfasi(this.onizleme, {super.key});
  @override
  State<DetaySayfasi> createState() => _DetaySayfasiState();
}

class _DetaySayfasiState extends State<DetaySayfasi> {
  Detay? _d;
  Ekler? _e;
  String? _hata;
  int? _sezon;
  Map<String, GecmisKaydi> _gecmis = {};

  @override
  void initState() {
    super.initState();
    _yukle();
  }

  Future<void> _yukle() async {
    setState(() => _hata = null);
    try {
      final d = await detay(widget.onizleme);
      final sezonlar = d.bolumler.map((b) => b.sezon).toSet().toList()..sort();
      setState(() {
        _d = d;
        _sezon = sezonlar.isEmpty ? null : (sezonlar.firstWhere((s) => s > 0, orElse: () => sezonlar.first));
      });
      if (d.tmdbId != null) {
        final e = await ekler(d.tmdbId!, d.onizleme.tur != Tur.movie);
        if (mounted) setState(() => _e = e);
      }
      _gecmisYukle();
    } catch (e) {
      if (mounted) setState(() => _hata = e.toString());
    }
  }

  Future<void> _gecmisYukle() async {
    try {
      final g = await gecmis();
      if (mounted) setState(() => _gecmis = {for (final e in g) e.anahtar: e});
    } catch (_) {}
  }

  bool get _turkce => (_e?.orijinalDil == 'tr') || (_d?.turkUlke ?? false);

  Onizleme get _p => _d?.onizleme ?? widget.onizleme;

  Future<void> _izle(Hedef h) async {
    h.turkce = h.turkce || _turkce;
    await kaynakSec(context, h, _p);
    _gecmisYukle();
  }

  @override
  Widget build(BuildContext context) {
    final d = _d;
    return Scaffold(
      extendBodyBehindAppBar: true,
      appBar: AppBar(backgroundColor: Colors.transparent),
      body: _hata != null
          ? HataGorunumu(_hata!, tekrar: _yukle)
          : CustomScrollView(slivers: [
              SliverToBoxAdapter(child: _ust()),
              if (d == null)
                const SliverToBoxAdapter(child: Padding(padding: EdgeInsets.all(40), child: Yukleniyor()))
              else ...[
                SliverToBoxAdapter(child: _bilgi(d)),
                if (d.bolumler.isNotEmpty) ..._bolumler(d),
                SliverToBoxAdapter(child: _oyuncular()),
                const SliverToBoxAdapter(child: SizedBox(height: 32)),
              ],
            ]),
    );
  }

  Widget _ust() {
    final p = _p;
    final boy = genis(context) ? 380.0 : 300.0;
    return SizedBox(
      height: boy,
      child: Stack(fit: StackFit.expand, children: [
        Resim(p.arkaplan ?? p.poster),
        const DecoratedBox(
          decoration: BoxDecoration(
            gradient: LinearGradient(
              begin: Alignment.topCenter,
              end: Alignment.bottomCenter,
              colors: [Color(0x88000000), Color(0x00000000), R.bg],
              stops: [0, 0.4, 1],
            ),
          ),
        ),
        Positioned(
          left: 16,
          right: 16,
          bottom: 8,
          child: _d?.logo != null
              ? Align(
                  alignment: Alignment.bottomLeft,
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxHeight: 90, maxWidth: 320),
                    child: Resim(_d!.logo,
                        fit: BoxFit.contain, yedek: _adYazisi(p.ad)),
                  ),
                )
              : _adYazisi(p.ad),
        ),
      ]),
    );
  }

  Widget _adYazisi(String ad) => Text(ad,
      style: TextStyle(fontSize: genis(context) ? 38 : 30, fontWeight: FontWeight.w800, height: 1.05));

  Widget _bilgi(Detay d) {
    final p = d.onizleme;
    final bilgi = [
      if (p.yil != null) p.yil!,
      if (d.sure != null) d.sure!,
      ...d.turler.take(3),
      if (d.puan != null) 'IMDb ${d.puan}',
    ].join(' · ');
    final ozet = (_e?.ozetTr?.isNotEmpty ?? false) ? _e!.ozetTr! : d.aciklama;
    final dizi = d.bolumler.isNotEmpty;
    final ilkBolum = dizi ? _devamEdilecekBolum(d) : null;
    final filmKaydi = !dizi ? _gecmis[d.filmHedefi.anahtar] : null;
    final fragman = d.fragman ?? _e?.fragman;
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 4, 16, 0),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        if (d.logo != null) Text(p.ad, style: const TextStyle(fontSize: 15, fontWeight: FontWeight.w700)),
        const SizedBox(height: 6),
        Text(bilgi, style: const TextStyle(color: R.soluk, fontSize: 13)),
        if (_turkce) ...[
          const SizedBox(height: 8),
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
            decoration: BoxDecoration(color: R.hazirBg, borderRadius: BorderRadius.circular(20)),
            child: const Text('Türk yapımı · Türkçe sesli kaynaklar', style: TextStyle(color: R.hazirFg, fontSize: 12)),
          ),
        ],
        const SizedBox(height: 14),
        Wrap(spacing: 10, runSpacing: 10, children: [
          if (!dizi && filmKaydi != null && !filmKaydi.bitti)
            FilledButton.icon(
              onPressed: () async {
                await kaldigiYerdenIzle(context, filmKaydi);
                _gecmisYukle();
              },
              icon: const Icon(Icons.play_arrow),
              label: Text('Devam et · ${filmKaydi.kalanEtiket}'),
            ),
          if (!dizi && filmKaydi != null && !filmKaydi.bitti)
            OutlinedButton.icon(
              onPressed: () => _izle(d.filmHedefi),
              icon: const Icon(Icons.list),
              label: const Text('Kaynak seç (baştan)'),
            )
          else if (!dizi)
            FilledButton.icon(
              onPressed: () => _izle(d.filmHedefi),
              icon: const Icon(Icons.play_arrow),
              label: const Text('İzle'),
            ),
          if (ilkBolum != null)
            FilledButton.icon(
              onPressed: () => _izle(ilkBolum.hedef),
              icon: const Icon(Icons.play_arrow),
              label: Text('S${ilkBolum.sezon} B${ilkBolum.no} izle'),
            ),
          if (fragman != null)
            OutlinedButton.icon(
              onPressed: () => youtubeOynat(context, fragman, '${p.ad} · Fragman'),
              icon: const Icon(Icons.movie_outlined),
              label: const Text('Fragman'),
            ),
        ]),
        const SizedBox(height: 16),
        if (ozet.isNotEmpty) Text(ozet, style: const TextStyle(color: R.metin, fontSize: 14.5, height: 1.4)),
      ]),
    );
  }

  /// İzlenen son bölüm bitmişse bir sonraki, yoksa o bölüm; hiç izlenmediyse ilk bölüm.
  Bolum? _devamEdilecekBolum(Detay d) {
    final liste = d.bolumler.where((b) => b.sezon > 0).toList();
    if (liste.isEmpty) return d.bolumler.first;
    GecmisKaydi? son;
    int sonNo = -1;
    for (var i = 0; i < liste.length; i++) {
      final g = _gecmis[liste[i].hedef.anahtar];
      if (g != null && (son == null || g.guncellendi > son.guncellendi)) {
        son = g;
        sonNo = i;
      }
    }
    if (son == null) return liste.first;
    if (son.bitti && sonNo + 1 < liste.length) return liste[sonNo + 1];
    return liste[sonNo];
  }

  List<Widget> _bolumler(Detay d) {
    final sezonlar = d.bolumler.map((b) => b.sezon).toSet().toList()..sort((a, b) => (a == 0 ? 999 : a).compareTo(b == 0 ? 999 : b));
    final liste = d.bolumler.where((b) => b.sezon == _sezon).toList();
    return [
      SliverToBoxAdapter(
        child: Padding(
          padding: const EdgeInsets.fromLTRB(16, 22, 16, 8),
          child: Row(children: [
            const Text('Bölümler', style: TextStyle(fontSize: 18, fontWeight: FontWeight.w700)),
            const Spacer(),
            if (sezonlar.length > 1)
              DropdownButton<int>(
                value: _sezon,
                dropdownColor: R.yuzey2,
                underline: const SizedBox.shrink(),
                items: [
                  for (final s in sezonlar)
                    DropdownMenuItem(value: s, child: Text(s == 0 ? 'Özel bölümler' : '$s. Sezon')),
                ],
                onChanged: (s) => setState(() => _sezon = s),
              )
            else if (_sezon != null)
              Text('$_sezon. Sezon', style: const TextStyle(color: R.soluk)),
          ]),
        ),
      ),
      SliverList.builder(
        itemCount: liste.length,
        itemBuilder: (_, i) => _bolumSatiri(liste[i]),
      ),
    ];
  }

  Widget _bolumSatiri(Bolum b) {
    final g = _gecmis[b.hedef.anahtar];
    final en = genis(context) ? 200.0 : 140.0;
    return InkWell(
      onTap: () {
        if (g != null && !g.bitti) {
          _bolumSecenek(b, g);
        } else {
          _izle(b.hedef);
        }
      },
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
        child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
          ClipRRect(
            borderRadius: BorderRadius.circular(8),
            child: SizedBox(
              width: en,
              height: en * 9 / 16,
              child: Stack(fit: StackFit.expand, children: [
                Resim(b.kucukResim ?? _p.arkaplan),
                const Center(child: Icon(Icons.play_circle_outline, size: 34, color: Colors.white70)),
                if (g != null)
                  Align(
                    alignment: Alignment.bottomCenter,
                    child: LinearProgressIndicator(
                        value: g.bitti ? 1 : g.ilerleme, minHeight: 3, backgroundColor: Colors.black45, color: R.metin),
                  ),
              ]),
            ),
          ),
          const SizedBox(width: 12),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text('${b.no}. ${b.baslik}', maxLines: 2, overflow: TextOverflow.ellipsis, style: const TextStyle(fontWeight: FontWeight.w600)),
              if (g != null)
                Text(g.bitti ? 'İzlendi' : g.kalanEtiket, style: const TextStyle(color: R.hazirFg, fontSize: 12)),
              if (b.ozet != null)
                Padding(
                  padding: const EdgeInsets.only(top: 4),
                  child: Text(b.ozet!,
                      maxLines: genis(context) ? 3 : 2,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(color: R.soluk, fontSize: 12.5)),
                ),
            ]),
          ),
        ]),
      ),
    );
  }

  void _bolumSecenek(Bolum b, GecmisKaydi g) {
    showModalBottomSheet(
      context: context,
      useRootNavigator: true,
      builder: (c) => SafeArea(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          ListTile(title: Text('${b.no}. ${b.baslik}'), subtitle: Text(g.kalanEtiket)),
          ListTile(
            leading: const Icon(Icons.play_arrow),
            title: const Text('Kaldığın yerden devam et'),
            onTap: () async {
              Navigator.pop(c);
              await kaldigiYerdenIzle(context, g);
              _gecmisYukle();
            },
          ),
          ListTile(
            leading: const Icon(Icons.list),
            title: const Text('Kaynak seç (baştan)'),
            onTap: () {
              Navigator.pop(c);
              _izle(b.hedef);
            },
          ),
        ]),
      ),
    );
  }

  Widget _oyuncular() {
    final liste = (_e != null && _e!.oyuncular.isNotEmpty) ? _e!.oyuncular : (_d?.oyuncular ?? []);
    if (liste.isEmpty) return const SizedBox.shrink();
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      const Baslik('Oyuncular'),
      SizedBox(
        height: 150,
        child: ListView.separated(
          scrollDirection: Axis.horizontal,
          padding: const EdgeInsets.symmetric(horizontal: 16),
          itemCount: liste.length,
          separatorBuilder: (_, __) => const SizedBox(width: 12),
          itemBuilder: (_, i) {
            final o = liste[i];
            return SizedBox(
              width: 84,
              child: Column(children: [
                ClipOval(
                  child: Resim(o.foto,
                      en: 76,
                      boy: 76,
                      yedek: Container(
                        color: R.yuzey2,
                        alignment: Alignment.center,
                        child: Text(o.ad.isEmpty ? '?' : o.ad.characters.first,
                            style: const TextStyle(fontSize: 26, color: R.soluk)),
                      )),
                ),
                const SizedBox(height: 6),
                Text(o.ad, maxLines: 2, textAlign: TextAlign.center, style: const TextStyle(fontSize: 12)),
                if (o.karakter.isNotEmpty)
                  Text(o.karakter,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      textAlign: TextAlign.center,
                      style: const TextStyle(fontSize: 11, color: R.silik)),
              ]),
            );
          },
        ),
      ),
    ]);
  }
}
