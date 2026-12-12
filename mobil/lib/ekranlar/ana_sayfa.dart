// Ana sayfa: öne çıkanlar, "Kaldığın yerden devam et", çok izlenen film ve
// diziler, Türk yapımları, trend animeler.

import 'dart:async';

import 'package:flutter/material.dart';

import '../modeller.dart';
import '../ortak.dart';
import '../servis.dart';
import '../tema.dart';
import 'detay.dart';
import 'oynat.dart';

class _Satir {
  final String baslik;
  final Tur tur;
  final Kaynak src;
  List<Onizleme>? ogeler;
  String? hata;
  _Satir(this.baslik, this.tur, this.src);
}

class AnaSayfa extends StatefulWidget {
  final VoidCallback kesfeteGit;
  const AnaSayfa({super.key, required this.kesfeteGit});
  @override
  State<AnaSayfa> createState() => AnaSayfaState();
}

class AnaSayfaState extends State<AnaSayfa> {
  late List<_Satir> _satirlar;
  List<GecmisKaydi> _devam = [], _gecmis = [];
  final _sayfa = PageController();
  int _oneCikanNo = 0;
  Timer? _zamanlayici;

  @override
  void initState() {
    super.initState();
    yenile();
    _zamanlayici = Timer.periodic(const Duration(seconds: 8), (_) {
      final n = _oneCikanlar.length;
      if (n > 1 && _sayfa.hasClients) {
        _sayfa.animateToPage((_oneCikanNo + 1) % n, duration: const Duration(milliseconds: 500), curve: Curves.easeOut);
      }
    });
  }

  @override
  void dispose() {
    _zamanlayici?.cancel();
    _sayfa.dispose();
    super.dispose();
  }

  void yenile() {
    _satirlar = [
      _Satir('Çok izlenen filmler', Tur.movie, Kaynak.top),
      _Satir('Çok izlenen diziler', Tur.series, Kaynak.top),
      _Satir('Türkçe dublajlı diziler ve çizgi filmler', Tur.series, Kaynak.dublaj),
      _Satir('Türkçe dublajlı Hint ve Asya dizileri', Tur.series, Kaynak.dublajAsya),
      _Satir('Türkçe dublajlı filmler', Tur.movie, Kaynak.dublaj),
      _Satir('Türk dizileri', Tur.series, Kaynak.dil('tr')),
      _Satir('Şu an trend animeler', Tur.anime, Kaynak.trend),
      _Satir('Türk filmleri', Tur.movie, Kaynak.dil('tr')),
    ];
    for (final s in _satirlar) {
      akis(s.tur, s.src).then((v) {
        if (mounted) setState(() => s.ogeler = v);
      }, onError: (e) {
        if (mounted) setState(() => s.hata = e.toString());
      });
    }
    gecmisYenile();
    if (mounted) setState(() {});
  }

  Future<void> gecmisYenile() async {
    try {
      final g = await gecmis();
      // yapım başına yalnız son açılan bölüm; o da bittiyse hiç görünmez
      final gorulen = <String>{};
      _gecmis = g;
      final l = g
          .where((e) => gorulen.add(e.metaId.isEmpty ? e.anahtar : e.metaId) && !e.bitti && e.hash.isNotEmpty)
          .take(20)
          .toList();
      if (mounted) setState(() => _devam = l);
    } catch (_) {}
  }

  List<Onizleme> get _oneCikanlar {
    final f = _satirlar[0].ogeler ?? [], d = _satirlar[1].ogeler ?? [];
    final out = <Onizleme>[];
    for (var i = 0; i < 6; i++) {
      if (i < f.length && f[i].arkaplan != null) out.add(f[i]);
      if (i < d.length && d[i].arkaplan != null) out.add(d[i]);
    }
    return out.take(8).toList();
  }

  void _ac(Onizleme p) async {
    await detayAc(context, p);
    gecmisYenile();
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: RefreshIndicator(
        onRefresh: () async => yenile(),
        child: CustomScrollView(slivers: [
          SliverToBoxAdapter(child: _oneCikan()),
          if (_devam.isNotEmpty) SliverToBoxAdapter(child: _devamSatiri()),
          for (final s in _satirlar)
            // dublaj listesi henüz yoksa boş satır görünmesin
            if ((s.src != Kaynak.dublaj && s.src != Kaynak.dublajAsya) || (s.ogeler?.isNotEmpty ?? false))
            SliverToBoxAdapter(
              child: PosterSatiri(baslik: s.baslik, ogeler: s.ogeler, hata: s.hata, ac: _ac),
            ),
          const SliverToBoxAdapter(child: SizedBox(height: 24)),
        ]),
      ),
    );
  }

  Widget _oneCikan() {
    final liste = _oneCikanlar;
    final ust = MediaQuery.paddingOf(context).top;
    final boy = genis(context) ? 440.0 : 380.0;
    if (liste.isEmpty) {
      return Container(
        height: boy * 0.6 + ust,
        padding: EdgeInsets.fromLTRB(16, ust + 16, 16, 16),
        alignment: Alignment.bottomLeft,
        child: const Row(children: [
          Logo(boy: 36),
          SizedBox(width: 10),
          Text('Watch Naphian', style: TextStyle(fontSize: 24, fontWeight: FontWeight.w800)),
        ]),
      );
    }
    return SizedBox(
      height: boy + ust,
      child: Stack(children: [
        PageView.builder(
          controller: _sayfa,
          itemCount: liste.length,
          onPageChanged: (i) => setState(() => _oneCikanNo = i),
          itemBuilder: (_, i) => _oneCikanKart(liste[i], ust),
        ),
        Positioned(
          top: ust + 10,
          left: 16,
          child: const Row(children: [
            Logo(boy: 30),
            SizedBox(width: 8),
            Text('Watch Naphian',
                style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, shadows: [Shadow(blurRadius: 8)])),
          ]),
        ),
        Positioned(
          right: 16,
          bottom: 18,
          child: Row(children: [
            for (var i = 0; i < liste.length; i++)
              Container(
                width: i == _oneCikanNo ? 22 : 12,
                height: 3,
                margin: const EdgeInsets.only(left: 5),
                color: i == _oneCikanNo ? R.metin : R.silik,
              ),
          ]),
        ),
      ]),
    );
  }

  Widget _oneCikanKart(Onizleme p, double ust) {
    return GestureDetector(
      onTap: () => _ac(p),
      child: Stack(fit: StackFit.expand, children: [
        Resim(p.arkaplan),
        const DecoratedBox(
          decoration: BoxDecoration(
            gradient: LinearGradient(
              begin: Alignment.topCenter,
              end: Alignment.bottomCenter,
              colors: [Color(0x99000000), Color(0x00000000), Color(0xCC0A0A0C), R.bg],
              stops: [0, 0.3, 0.75, 1],
            ),
          ),
        ),
        Positioned(
          left: 16,
          right: 16,
          bottom: 34,
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(p.ad,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: genis(context) ? 40 : 30, fontWeight: FontWeight.w800, height: 1.05)),
            const SizedBox(height: 8),
            Text(
              [if (p.yil != null) p.yil!, ...p.turler.take(3), if (p.puan != null) 'IMDb ${p.puan}'].join(' · '),
              style: const TextStyle(fontSize: 13, fontWeight: FontWeight.w600),
            ),
            if (p.aciklama != null) ...[
              const SizedBox(height: 6),
              SizedBox(
                width: 620,
                child: Text(p.aciklama!,
                    maxLines: 2, overflow: TextOverflow.ellipsis, style: const TextStyle(color: R.soluk, fontSize: 13)),
              ),
            ],
            const SizedBox(height: 14),
            Row(children: [
              FilledButton.icon(
                onPressed: () => _ac(p),
                icon: const Icon(Icons.play_arrow),
                label: const Text('İzle'),
              ),
              const SizedBox(width: 10),
              OutlinedButton(onPressed: () => _ac(p), child: const Text('Detaylar')),
            ]),
          ]),
        ),
      ]),
    );
  }

  Widget _devamSatiri() {
    final en = genis(context) ? 300.0 : 240.0;
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      const Baslik('Kaldığın yerden devam et'),
      SizedBox(
        height: en * 9 / 16,
        child: ListView.separated(
          scrollDirection: Axis.horizontal,
          padding: const EdgeInsets.symmetric(horizontal: 16),
          itemCount: _devam.length,
          separatorBuilder: (_, __) => const SizedBox(width: 10),
          itemBuilder: (_, i) => _devamKart(_devam[i], en),
        ),
      ),
    ]);
  }

  Widget _devamKart(GecmisKaydi e, double en) {
    return InkWell(
      borderRadius: BorderRadius.circular(10),
      onTap: () async {
        await kaldigiYerdenIzle(context, e);
        gecmisYenile();
      },
      onLongPress: () => _devamMenusu(e),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(10),
        child: SizedBox(
          width: en,
          child: Stack(fit: StackFit.expand, children: [
            Resim(e.arkaplan ?? e.poster),
            const DecoratedBox(
              decoration: BoxDecoration(
                gradient: LinearGradient(
                  begin: Alignment.topCenter,
                  end: Alignment.bottomCenter,
                  colors: [Color(0x00000000), Color(0xE6000000)],
                  stops: [0.35, 1],
                ),
              ),
            ),
            Positioned(
              left: 12,
              right: 12,
              bottom: 10,
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Text(e.baslik,
                    maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontWeight: FontWeight.w700)),
                Text(e.kalanEtiket, style: const TextStyle(fontSize: 12, color: R.soluk)),
                const SizedBox(height: 6),
                ClipRRect(
                  borderRadius: BorderRadius.circular(2),
                  child: LinearProgressIndicator(
                    value: e.ilerleme,
                    minHeight: 3,
                    backgroundColor: R.yuzey3,
                    color: R.metin,
                  ),
                ),
              ]),
            ),
          ]),
        ),
      ),
    );
  }

  void _devamMenusu(GecmisKaydi e) {
    showModalBottomSheet(
      context: context,
      useRootNavigator: true,
      builder: (c) => SafeArea(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          ListTile(title: Text(e.baslik, style: const TextStyle(fontWeight: FontWeight.w700)), subtitle: Text(e.kalanEtiket)),
          ListTile(
            leading: const Icon(Icons.play_arrow),
            title: const Text('Devam et'),
            onTap: () async {
              Navigator.pop(c);
              await kaldigiYerdenIzle(context, e);
              gecmisYenile();
            },
          ),
          if (e.metaId.isNotEmpty)
            ListTile(
              leading: const Icon(Icons.info_outline),
              title: const Text('Detaylara git'),
              onTap: () {
                Navigator.pop(c);
                _ac(e.onizleme);
              },
            ),
          ListTile(
            leading: const Icon(Icons.close, color: R.tehlike),
            title: const Text('Listeden kaldır'),
            onTap: () async {
              Navigator.pop(c);
              try {
                // dizinin öbür yarım bölümleri de gider, yoksa yerine onlar çıkardı
                for (final x in _gecmis.where((x) => x.metaId.isNotEmpty && x.metaId == e.metaId && !x.bitti && x.anahtar != e.anahtar)) {
                  await gecmistenSil(x.anahtar);
                }
                await gecmistenSil(e.anahtar);
                setState(() => _devam.remove(e));
              } catch (x) {
                bildir(context, x.toString(), hata: true);
              }
            },
          ),
        ]),
      ),
    );
  }
}
