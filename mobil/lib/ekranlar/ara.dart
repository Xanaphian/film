// Keşfet: arama (film, dizi, anime) ve türe göre göz atma.

import 'dart:async';

import 'package:flutter/material.dart';

import '../modeller.dart';
import '../ortak.dart';
import '../servis.dart';
import '../tema.dart';
import 'detay.dart';

const _turler = {
  Tur.movie: [
    ('Action', 'Aksiyon'), ('Comedy', 'Komedi'), ('Drama', 'Dram'), ('Thriller', 'Gerilim'),
    ('Horror', 'Korku'), ('Sci-Fi', 'Bilim kurgu'), ('Animation', 'Animasyon'), ('Romance', 'Romantik'),
    ('Crime', 'Suç'), ('Family', 'Aile'), ('Documentary', 'Belgesel'),
  ],
  Tur.series: [
    ('Drama', 'Dram'), ('Comedy', 'Komedi'), ('Crime', 'Suç'), ('Thriller', 'Gerilim'),
    ('Sci-Fi', 'Bilim kurgu'), ('Animation', 'Animasyon'), ('Mystery', 'Gizem'), ('Reality-TV', 'Gerçeklik'),
  ],
  Tur.anime: [
    ('Action', 'Aksiyon'), ('Adventure', 'Macera'), ('Comedy', 'Komedi'), ('Drama', 'Dram'),
    ('Fantasy', 'Fantastik'), ('Romance', 'Romantik'), ('Sci-Fi', 'Bilim kurgu'), ('Slice of Life', 'Gündelik'),
  ],
};

class AraSayfasi extends StatefulWidget {
  const AraSayfasi({super.key});
  @override
  State<AraSayfasi> createState() => _AraSayfasiState();
}

class _AraSayfasiState extends State<AraSayfasi> {
  final _q = TextEditingController();
  Timer? _gecikme;
  String _sorgu = '';
  Map<Tur, List<Onizleme>?> _sonuc = {};
  Map<Tur, String?> _hatalar = {};

  // göz atma
  Tur _tur = Tur.movie;
  String? _secTur; // null: çok izlenen, 'tr': Türk yapımları
  List<Onizleme> _liste = [];
  bool _yukleniyor = false, _bitti = false;
  String? _listeHata;
  final _kaydir = ScrollController();

  @override
  void initState() {
    super.initState();
    _gozat(sifirla: true);
    _kaydir.addListener(() {
      if (_kaydir.position.pixels > _kaydir.position.maxScrollExtent - 600) _gozat();
    });
  }

  @override
  void dispose() {
    _gecikme?.cancel();
    _kaydir.dispose();
    super.dispose();
  }

  void _yazildi(String v) {
    _gecikme?.cancel();
    _gecikme = Timer(const Duration(milliseconds: 450), () => _ara(v.trim()));
  }

  void _ara(String q) {
    _gecikme?.cancel(); // silinen ya da zaten aranan yazı yeniden aranmasın
    setState(() {
      _sorgu = q;
      _sonuc = {for (final t in Tur.values) t: null};
      _hatalar = {};
    });
    if (q.isEmpty) return;
    for (final t in Tur.values) {
      ara(t, q).then((v) {
        if (mounted && _sorgu == q) setState(() => _sonuc[t] = v);
      }, onError: (e) {
        if (mounted && _sorgu == q) setState(() => _hatalar[t] = e.toString());
      });
    }
  }

  Kaynak get _kaynak => _secTur == null ? Kaynak.top : (_secTur == 'tr' ? Kaynak.dil('tr') : Kaynak.tur(_secTur!));

  int _gozatNo = 0;
  Future<void> _gozat({bool sifirla = false}) async {
    if (sifirla) {
      _gozatNo++; // önceki türün süren isteği yenisini engellemesin
      _yukleniyor = false;
      _liste = [];
      _bitti = false;
      _listeHata = null;
    }
    if (_yukleniyor || _bitti) return;
    setState(() => _yukleniyor = true);
    final no = _gozatNo;
    try {
      final v = await akis(_tur, _kaynak, atla: _liste.length);
      if (!mounted || no != _gozatNo) return;
      setState(() {
        final once = _liste.map((e) => e.id).toSet();
        final yeni = v.where((e) => !once.contains(e.id)).toList();
        _liste.addAll(yeni);
        if (yeni.isEmpty) _bitti = true;
      });
    } catch (e) {
      if (mounted && no == _gozatNo) setState(() => _listeHata = e.toString());
    } finally {
      if (mounted && no == _gozatNo) setState(() => _yukleniyor = false);
    }
  }

  void _ac(Onizleme p) => detayAc(context, p);

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: SafeArea(
        bottom: false,
        child: Column(children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 8),
            child: TextField(
              controller: _q,
              onChanged: _yazildi,
              onSubmitted: (v) => _ara(v.trim()),
              textInputAction: TextInputAction.search,
              decoration: InputDecoration(
                hintText: 'Film, dizi, anime ara',
                prefixIcon: const Icon(Icons.search, color: R.soluk),
                suffixIcon: _q.text.isEmpty
                    ? null
                    : IconButton(
                        icon: const Icon(Icons.close, color: R.soluk),
                        onPressed: () {
                          _q.clear();
                          _ara('');
                        },
                      ),
              ),
            ),
          ),
          Expanded(child: _sorgu.isEmpty ? _gozatGorunumu() : _aramaGorunumu()),
        ]),
      ),
    );
  }

  Widget _aramaGorunumu() {
    final hepsiBos = Tur.values.every((t) => _sonuc[t] != null && _sonuc[t]!.isEmpty);
    if (hepsiBos) return HataGorunumu('"$_sorgu" için sonuç yok');
    return ListView(children: [
      for (final t in Tur.values)
        PosterSatiri(baslik: t.etiket, ogeler: _sonuc[t], hata: _hatalar[t], ac: _ac),
      const SizedBox(height: 24),
    ]);
  }

  Widget _cip(String yazi, bool secili, VoidCallback f) => Padding(
        padding: const EdgeInsets.only(right: 8),
        child: ChoiceChip(
          label: Text(yazi, style: TextStyle(color: secili ? R.bg : R.metin)),
          selected: secili,
          onSelected: (_) => f(),
        ),
      );

  Widget _gozatGorunumu() {
    final en = posterGenisligi(context);
    return Column(children: [
      SizedBox(
        height: 44,
        child: ListView(scrollDirection: Axis.horizontal, padding: const EdgeInsets.symmetric(horizontal: 16), children: [
          for (final t in Tur.values)
            _cip(t.etiket, _tur == t, () {
              setState(() {
                _tur = t;
                _secTur = null;
              });
              _gozat(sifirla: true);
            }),
        ]),
      ),
      SizedBox(
        height: 44,
        child: ListView(scrollDirection: Axis.horizontal, padding: const EdgeInsets.symmetric(horizontal: 16), children: [
          _cip('Çok izlenen', _secTur == null, () {
            setState(() => _secTur = null);
            _gozat(sifirla: true);
          }),
          if (_tur != Tur.anime)
            _cip('Türk yapımları', _secTur == 'tr', () {
              setState(() => _secTur = 'tr');
              _gozat(sifirla: true);
            }),
          for (final (k, ad) in _turler[_tur]!)
            _cip(ad, _secTur == k, () {
              setState(() => _secTur = k);
              _gozat(sifirla: true);
            }),
        ]),
      ),
      const SizedBox(height: 6),
      Expanded(
        child: _listeHata != null && _liste.isEmpty
            ? HataGorunumu(_listeHata!, tekrar: () => _gozat(sifirla: true))
            : _liste.isEmpty && _yukleniyor
                ? const Yukleniyor()
                : LayoutBuilder(builder: (_, k) {
                    // telefonda 3 sütun, genişledikçe afiş boyunda sütun eklenir
                    final sutun = ((k.maxWidth - 32 + 10) / (en + 10)).floor().clamp(3, 9);
                    final hucre = (k.maxWidth - 32 - (sutun - 1) * 10) / sutun;
                    return GridView.builder(
                      controller: _kaydir,
                      padding: const EdgeInsets.fromLTRB(16, 4, 16, 24),
                      gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
                        crossAxisCount: sutun,
                        childAspectRatio: hucre / (hucre * 1.5 + 44),
                        crossAxisSpacing: 10,
                        mainAxisSpacing: 12,
                      ),
                      itemCount: _liste.length,
                      itemBuilder: (_, i) => PosterKart(_liste[i], en: hucre, onTap: () => _ac(_liste[i])),
                    );
                  }),
      ),
    ]);
  }
}
