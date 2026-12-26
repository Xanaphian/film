// Film/dizi detayı: bilgiler, sezon ve bölümler, oyuncular; "İzle" ile kaynak listesi.

import 'dart:async';

import 'package:flutter/material.dart';

import '../indirmeler.dart';
import '../modeller.dart';
import '../ortak.dart';
import '../servis.dart';
import '../tema.dart';
import 'indirilenler.dart';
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

  /// Yabancı yapımın Türkçe dublajlı kopyası bulundu mu, kullanıcı hangisini seçti
  bool _dublajVar = false, _dublajBakildi = false, _dublajBakilamadi = false;
  bool? _dublajSecim;

  /// Resmî YouTube kanallarındaki Türkçe dublajlı bölümler
  List<ResmiVideo> _resmi = [];

  /// Bölüm listesi dublaj kipinde mi (dublajı olmayanda "Dublaj yok" yazar), karşılıklar bulundu mu
  bool _resmiAcik = false, _eslesti = true;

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
      unawaited(_resmiBak());
      await _gecmisYukle();
      unawaited(_dublajBak());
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

  /// Filmin (dizide sıradaki bölümün) kopyalarına bakar: dublajlısı varsa "Dublaj" seçeneği çıkar.
  Future<void> _dublajBak() async {
    final d = _d;
    if (d == null || _turkce) return;
    try {
      final (l, _) = await kaynaklar(d.bolumler.isEmpty ? d.filmHedefi : _devamEdilecekBolum(d)!.hedef);
      if (mounted) {
        setState(() {
          _dublajVar = l.any((k) => k.dublajli);
          _dublajBakildi = true;
        });
      }
    } catch (_) {
      if (mounted) setState(() => _dublajBakilamadi = true);
    }
  }

  Future<void> _resmiBak() async {
    final d = _d;
    if (d == null) return;
    final e = _e;
    final ad = e != null && e.orijinalDil == 'en' ? e.orijinalAd ?? d.onizleme.ad : d.onizleme.ad;
    final yil = int.tryParse(RegExp(r'^\d{4}').stringMatch(d.onizleme.yil ?? '') ?? '') ?? 0;
    try {
      // ilk açılışta sunucu bölümleri arkada eşler, yarım dakikayı bulabilir
      for (var n = 0; n < 20; n++) {
        final (l, tamam) = await resmiDublaj(d.onizleme.id, ad, e?.adTr ?? '', dizi: d.bolumler.isNotEmpty, yil: yil);
        if (!mounted) return;
        if (n == 0 || tamam) {
          setState(() {
            _resmi = l;
            _eslesti = tamam;
          });
        }
        if (tamam) return;
        await Future<void>.delayed(const Duration(seconds: 4));
        if (!mounted) return;
      }
    } catch (_) {}
    if (mounted) setState(() => _eslesti = true);
  }

  /// Türkçe bölüm: yarım kaldıysa kaldığı yerden
  Future<void> _resmiOynat(ResmiVideo v) async {
    final k = resmiKayit(_p, v, imdbId: _d?.imdbId, tek: _resmi.length == 1);
    final eski = _gecmis[k.anahtar];
    if (eski != null && eski.hash == k.hash && !eski.bitti) k.konum = eski.konum;
    await youtubeOynat(context, v.id, '${_p.ad} · ${v.etiket}', kayit: k);
    _gecmisYukle();
  }

  void _resmiTikla() {
    final sezonlar = _resmi.map((v) => v.kart?.$1).whereType<int>().toSet();
    if (_resmi.length < 2 || (_d?.bolumler.isEmpty ?? true) || (_eslesti && sezonlar.isEmpty)) return _resmiAc();
    setState(() {
      _resmiAcik = !_resmiAcik;
      // açık sezonda hiç dublaj yoksa dublajlı ilk sezona geçilir
      if (_resmiAcik && sezonlar.isNotEmpty && !sezonlar.contains(_sezon)) _sezon = sezonlar.reduce((a, b) => a < b ? a : b);
    });
  }

  void _resmiAc() {
    if (_resmi.length == 1) {
      _resmiOynat(_resmi.first);
      return;
    }
    // bölmeler: sezonlar ve (varsa) birkaç bölümün arka arkaya olduğu uzun videolar (-1)
    final bolmeler = _resmi.where((v) => !v.uzun).map((v) => v.sezon).whereType<int>().toSet().toList()..sort();
    if (_resmi.any((v) => v.uzun) && _resmi.any((v) => !v.uzun)) bolmeler.add(-1);
    int? secili;
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (c) => StatefulBuilder(
        builder: (c, yenile) {
          final liste = _resmi
              .where((v) => secili == null || (secili == -1 ? v.uzun : !v.uzun && v.sezon == secili))
              .toList();
          return DraggableScrollableSheet(
            expand: false,
            initialChildSize: 0.75,
            maxChildSize: 0.95,
            builder: (c, kaydir) => Column(children: [
              if (bolmeler.length > 1 || (bolmeler.isNotEmpty && _resmi.length > 20))
                SizedBox(
                  height: 48,
                  child: ListView(
                    scrollDirection: Axis.horizontal,
                    padding: const EdgeInsets.symmetric(horizontal: 12),
                    children: [
                      for (final b in <int?>[null, ...bolmeler])
                        Padding(
                          padding: const EdgeInsets.only(right: 8),
                          child: ChoiceChip(
                            label: Text(b == null ? 'Hepsi' : (b == -1 ? 'Uzun videolar' : '$b. sezon'),
                                style: TextStyle(color: secili == b ? R.bg : R.metin)),
                            selected: secili == b,
                            onSelected: (_) => yenile(() => secili = b),
                          ),
                        ),
                    ],
                  ),
                ),
              Expanded(
                child: ListView.builder(
                  controller: kaydir,
                  itemCount: liste.length,
                  itemBuilder: (c, i) {
                    final v = liste[i];
                    return ListTile(
                      leading: ClipRRect(
                        borderRadius: BorderRadius.circular(6),
                        child: SizedBox(width: 96, height: 54, child: Resim(v.kapak)),
                      ),
                      title: Text(v.etiket, maxLines: 2, overflow: TextOverflow.ellipsis),
                      subtitle: Text(v.kanal, maxLines: 1, style: const TextStyle(color: R.soluk, fontSize: 12)),
                      onTap: () {
                        Navigator.pop(c);
                        _resmiOynat(v);
                      },
                    );
                  },
                ),
              ),
            ]),
          );
        },
      ),
    );
  }

  Widget _resmiDugme() => ActionChip(
        avatar: const Icon(Icons.smart_display, size: 18, color: R.metin),
        label: Text(_resmi.length == 1 ? 'Türkçe izle · YouTube' : 'Türkçe bölümler (${_resmi.length}) · YouTube',
            style: const TextStyle(color: R.metin)),
        onPressed: _resmiTikla,
      );

  /// Seçilmediyse bu yapımın son izlendiği ses
  bool get _dublaj {
    if (_dublajBakildi && !_dublajVar) return false;
    if (_dublajSecim != null) return _dublajSecim!;
    final d = _d;
    if (d == null) return false;
    GecmisKaydi? son;
    for (final a in [d.filmHedefi.anahtar, for (final b in d.bolumler) b.hedef.anahtar]) {
      final g = _gecmis[a];
      if (g != null && g.resmi == null && (son == null || g.guncellendi > son.guncellendi)) son = g;
    }
    return son?.sesDili == 'tr';
  }

  /// Oynatıcıya verilecek ses: dublajda Türkçe, altyazılıda hep yapımın kendi dili
  /// (bilinmiyorsa null: açarken bulunur).
  String? get _sesDili {
    if (_turkce) return null;
    if (_dublaj) return 'tr';
    final o = _e?.orijinalDil ?? '';
    return o.length == 2 && o != 'xx' ? o : null;
  }

  bool get _turkce => (_e?.orijinalDil == 'tr') || (_d?.turkUlke ?? false);

  Onizleme get _p => _d?.onizleme ?? widget.onizleme;

  /// liste: kaynak listesini aç; değilse en iyi kaynak kendiliğinden oynar.
  Future<void> _izle(Hedef h, {bool liste = false}) async {
    h.turkce = h.turkce || _turkce;
    h.sesDili = _sesDili;
    if (liste) {
      await kaynakSec(context, h, _p);
    } else {
      await hizliIzle(context, h, _p);
    }
    _gecmisYukle();
  }

  /// Kaldığı yerden; ses seçimi değiştiyse aynı yerden ama öteki sesli kopyayla.
  Future<void> _devam(GecmisKaydi g) async {
    if (_dublajSecim != null && _dublajSecim != (g.sesDili == 'tr' || g.resmi != null)) {
      final h = g.hedef
        ..turkce = _turkce
        ..sesDili = _sesDili;
      await hizliIzle(context, h, _p, onceki: g);
    } else {
      await kaldigiYerdenIzle(context, g);
    }
    _gecmisYukle();
  }

  /// Bir bölümün / filmin süresi (dakika): indirme boyutu tahmini için
  int _dakika(Detay d) => sureDakika(d.sure) ?? (d.bolumler.isNotEmpty ? 45 : 110);

  void _indir(List<(Hedef, String)> hedefler) {
    final d = _d;
    if (d == null) return;
    for (final (h, _) in hedefler) {
      h.turkce = h.turkce || _turkce;
      h.sesDili = _sesDili;
    }
    indirmeOnayi(context, hedefler, _p, _dakika(d));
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
          left: genis(context) ? 32 : 16,
          right: genis(context) ? 32 : 16,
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
    final sutun = Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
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
        if (_turkce && _resmi.isNotEmpty) ...[const SizedBox(height: 12), _resmiDugme()],
        if (!_turkce) ...[
          const SizedBox(height: 12),
          Wrap(spacing: 8, crossAxisAlignment: WrapCrossAlignment.center, children: [
            for (final (tr, ad) in [(false, 'Altyazılı'), if (_dublajVar || _dublaj) (true, 'Dublaj')])
              ChoiceChip(
                label: Text(ad, style: TextStyle(color: _dublaj == tr ? R.bg : R.metin)),
                selected: _dublaj == tr,
                onSelected: (_) => setState(() => _dublajSecim = tr),
              ),
            if (_resmi.isNotEmpty)
              _resmiDugme()
            else if (!_dublajVar && !_dublaj && !_dublajBakilamadi)
              Text(_dublajBakildi ? 'Türkçe dublajı yok' : 'Türkçe dublaj aranıyor…',
                  style: const TextStyle(color: R.silik, fontSize: 12.5)),
          ]),
          if (_e?.nerede.isNotEmpty ?? false)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Text("Türkiye'de: ${_e!.nerede.join(', ')} (JustWatch)", style: const TextStyle(color: R.soluk, fontSize: 12.5)),
            ),
        ],
        const SizedBox(height: 14),
        Wrap(spacing: 10, runSpacing: 10, children: [
          if (!dizi && filmKaydi != null && !filmKaydi.bitti)
            FilledButton.icon(
              onPressed: () => _devam(filmKaydi),
              icon: const Icon(Icons.play_arrow),
              label: Text('Devam et · ${filmKaydi.kalanEtiket}'),
            ),
          if (!dizi && filmKaydi != null && !filmKaydi.bitti)
            OutlinedButton.icon(
              onPressed: () => _izle(d.filmHedefi),
              icon: const Icon(Icons.replay),
              label: const Text('Baştan izle'),
            )
          else if (!dizi)
            FilledButton.icon(
              onPressed: () => _izle(d.filmHedefi),
              icon: const Icon(Icons.play_arrow),
              label: const Text('İzle'),
            ),
          if (ilkBolum != null)
            // yarım kalan bölüm baştan başlayıp kaldığı yeri silmesin
            if (_yarim(ilkBolum) case final g?)
              FilledButton.icon(
                onPressed: () => _devam(g),
                icon: const Icon(Icons.play_arrow),
                label: Text('Devam et · ${g.kalanEtiket}'),
              )
            else
              FilledButton.icon(
                onPressed: () => _izle(ilkBolum.hedef),
                icon: const Icon(Icons.play_arrow),
                label: Text('S${ilkBolum.sezon} B${ilkBolum.no} izle'),
              ),
          OutlinedButton.icon(
            onPressed: () => _izle(dizi ? (ilkBolum ?? d.bolumler.first).hedef : d.filmHedefi, liste: true),
            icon: const Icon(Icons.format_list_bulleted),
            label: const Text('Kaynaklar'),
          ),
          if (!dizi)
            ListenableBuilder(
              listenable: Indirmeler.i,
              builder: (c, _) {
                final x = Indirmeler.i.bul(d.filmHedefi.anahtar);
                if (x != null && x.bitti) {
                  return OutlinedButton.icon(
                    onPressed: () => indirileniOynat(context, x),
                    icon: const Icon(Icons.download_done, color: R.hazirFg),
                    label: const Text('İndirildi · izle'),
                  );
                }
                if (x != null && x.durum != IndirmeDurumu.hata) {
                  return OutlinedButton.icon(
                    onPressed: null,
                    icon: const SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2)),
                    label: Text(x.durum == IndirmeDurumu.iniyor ? 'İndiriliyor · %${(x.yuzde * 100).round()}' : 'İndirme sırada'),
                  );
                }
                return OutlinedButton.icon(
                  onPressed: () => _indir([(d.filmHedefi, '')]),
                  icon: const Icon(Icons.download_outlined),
                  label: const Text('İndir'),
                );
              },
            ),
          if (fragman != null)
            OutlinedButton.icon(
              onPressed: () => youtubeOynat(context, fragman, '${p.ad} · Fragman'),
              icon: const Icon(Icons.movie_outlined),
              label: const Text('Fragman'),
            ),
        ]),
        const SizedBox(height: 16),
        if (ozet.isNotEmpty)
          ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 760),
            child: Text(ozet, style: const TextStyle(color: R.metin, fontSize: 14.5, height: 1.45)),
          ),
      ]);
    return Padding(
      padding: EdgeInsets.fromLTRB(genis(context) ? 32 : 16, 4, genis(context) ? 32 : 16, 0),
      child: genis(context) && p.poster != null
          ? Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
              ClipRRect(
                borderRadius: BorderRadius.circular(12),
                child: Resim(p.poster, en: 180, boy: 270),
              ),
              const SizedBox(width: 28),
              Expanded(child: sutun),
            ])
          : sutun,
    );
  }

  GecmisKaydi? _yarim(Bolum b) {
    final g = _gecmis[b.hedef.anahtar];
    return g != null && !g.bitti && g.konum > 5 ? g : null;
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
            Text(_resmiAcik ? 'Türkçe bölümler' : 'Bölümler', style: const TextStyle(fontSize: 18, fontWeight: FontWeight.w700)),
            const Spacer(),
            if (_resmiAcik)
              TextButton(onPressed: _resmiAc, child: Text(_eslesti ? 'Tüm videolar (${_resmi.length})' : 'Eşleştiriliyor…'))
            else
              Text('${liste.length} bölüm', style: const TextStyle(color: R.soluk, fontSize: 13)),
            if (liste.isNotEmpty && !_resmiAcik)
              TextButton.icon(
                onPressed: () => _indir([
                  for (final b in liste)
                    if (Indirmeler.i.bul(b.hedef.anahtar) == null) (b.hedef, b.baslik)
                ]),
                icon: const Icon(Icons.download_outlined, size: 18),
                label: const Text('Sezonu indir'),
              ),
          ]),
        ),
      ),
      if (sezonlar.length > 1)
        SliverToBoxAdapter(
          child: SizedBox(
            height: 44,
            child: ListView(scrollDirection: Axis.horizontal, padding: const EdgeInsets.symmetric(horizontal: 16), children: [
              for (final s in sezonlar)
                Padding(
                  padding: const EdgeInsets.only(right: 8),
                  child: ChoiceChip(
                    label: Text(s == 0 ? 'Özel' : '$s. Sezon', style: TextStyle(color: s == _sezon ? R.bg : R.metin)),
                    selected: s == _sezon,
                    onSelected: (_) => setState(() => _sezon = s),
                  ),
                ),
            ]),
          ),
        ),
      if (genis(context))
        SliverPadding(
          padding: const EdgeInsets.symmetric(horizontal: 16),
          sliver: SliverGrid.builder(
            gridDelegate: SliverGridDelegateWithMaxCrossAxisExtent(
                maxCrossAxisExtent: 560, mainAxisExtent: MediaQuery.sizeOf(context).width >= 1100 ? 148 : 140),
            itemCount: liste.length,
            itemBuilder: (_, i) => _resmiAcik ? _resmiSatiri(liste[i]) : _bolumSatiri(liste[i]),
          ),
        )
      else
        SliverList.builder(
          itemCount: liste.length,
          itemBuilder: (_, i) => _resmiAcik ? _resmiSatiri(liste[i]) : _bolumSatiri(liste[i]),
        ),
    ];
  }

  /// Dublaj kipindeki bölüm: Türkçesi varsa oynar, yoksa soluk durur
  Widget _resmiSatiri(Bolum b) {
    final v = _resmi.where((v) => v.kart == (b.sezon, b.no)).firstOrNull;
    final en = genis(context) ? 190.0 : 140.0;
    return InkWell(
      onTap: v == null ? null : () => _resmiOynat(v),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
        child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
          ClipRRect(
            borderRadius: BorderRadius.circular(8),
            child: SizedBox(
              width: en,
              height: en * 9 / 16,
              child: Stack(fit: StackFit.expand, children: [
                Opacity(opacity: v == null ? 0.28 : 1, child: Resim(b.kucukResim ?? _p.arkaplan)),
                if (v != null)
                  const Center(child: Icon(Icons.play_circle_outline, size: 34, color: Colors.white70))
                else if (_eslesti)
                  const Center(child: Text('Dublaj yok', style: TextStyle(fontWeight: FontWeight.w600))),
              ]),
            ),
          ),
          const SizedBox(width: 12),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text('${b.no}. ${v == null || v.ad == '${v.bolum}. bölüm' ? b.baslik : v.ad}',
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontWeight: FontWeight.w600, color: v == null ? R.silik : R.metin)),
              if (v != null) Text('${v.kanal} · YouTube', maxLines: 1, style: const TextStyle(color: R.soluk, fontSize: 12)),
            ]),
          ),
        ]),
      ),
    );
  }

  Widget _bolumSatiri(Bolum b) {
    final g = _gecmis[b.hedef.anahtar];
    final en = genis(context) ? 190.0 : 140.0;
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
              Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Expanded(
                  child: Text('${b.no}. ${b.baslik}',
                      maxLines: 2, overflow: TextOverflow.ellipsis, style: const TextStyle(fontWeight: FontWeight.w600)),
                ),
                SizedBox(
                  width: 40,
                  height: 28,
                  child: OverflowBox(
                    maxWidth: 48,
                    maxHeight: 48,
                    child: IndirDugmesi(hedef: b.hedef, indir: () => _indir([(b.hedef, b.baslik)])),
                  ),
                ),
              ]),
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
            onTap: () {
              Navigator.pop(c);
              _devam(g);
            },
          ),
          ListTile(
            leading: const Icon(Icons.replay),
            title: const Text('Baştan izle'),
            onTap: () {
              Navigator.pop(c);
              _izle(b.hedef);
            },
          ),
          ListTile(
            leading: const Icon(Icons.format_list_bulleted),
            title: const Text('Kaynak seç'),
            onTap: () {
              Navigator.pop(c);
              _izle(b.hedef, liste: true);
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
