// YouTube araması ve oynatma (video sunucuda hazırlanır, görüntü ve ses sunucudan akar).

import 'package:flutter/material.dart';

import '../ortak.dart';
import '../servis.dart';
import '../tema.dart';
import 'oynat.dart';

class YoutubeSayfasi extends StatefulWidget {
  const YoutubeSayfasi({super.key});
  @override
  State<YoutubeSayfasi> createState() => _YoutubeSayfasiState();
}

class _YoutubeSayfasiState extends State<YoutubeSayfasi> {
  final _q = TextEditingController();
  List<YtVideo>? _sonuc;
  bool _yukleniyor = false;
  String? _hata;
  int _no = 0; // geç gelen eski arama yenisinin yerine geçmesin

  Future<void> _ara() async {
    final q = _q.text.trim();
    if (q.isEmpty) return;
    FocusScope.of(context).unfocus();
    final no = ++_no;
    setState(() {
      _yukleniyor = true;
      _hata = null;
    });
    try {
      final v = await youtubeAra(q);
      if (mounted && no == _no) setState(() => _sonuc = v);
    } catch (e) {
      if (mounted && no == _no) setState(() => _hata = e.toString());
    } finally {
      if (mounted && no == _no) setState(() => _yukleniyor = false);
    }
  }

  String _sure(int s) {
    if (s <= 0) return '';
    final sa = s ~/ 3600, dk = (s % 3600) ~/ 60, sn = s % 60;
    final d = sn.toString().padLeft(2, '0');
    return sa > 0 ? '$sa:${dk.toString().padLeft(2, '0')}:$d' : '$dk:$d';
  }

  String _izlenme(int n) {
    if (n >= 1000000) return '${(n / 1000000).toStringAsFixed(1)} Mn izlenme';
    if (n >= 1000) return '${(n / 1000).toStringAsFixed(0)} B izlenme';
    return n > 0 ? '$n izlenme' : '';
  }

  @override
  Widget build(BuildContext context) {
    final s = _sonuc;
    return Scaffold(
      body: SafeArea(
        bottom: false,
        child: Column(children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 8),
            child: TextField(
              controller: _q,
              textInputAction: TextInputAction.search,
              onSubmitted: (_) => _ara(),
              decoration: InputDecoration(
                hintText: "YouTube'da ara",
                prefixIcon: const Icon(Icons.smart_display, color: R.soluk),
                suffixIcon: IconButton(icon: const Icon(Icons.search, color: R.soluk), onPressed: _ara),
              ),
            ),
          ),
          Expanded(
            child: _yukleniyor
                ? const Yukleniyor(metin: 'Aranıyor…')
                : _hata != null
                    ? HataGorunumu(_hata!, tekrar: _ara)
                    : s == null
                        ? const HataGorunumu('Dizi bölümleri, belgeseller, maç özetleri… YouTube\'da ara ve burada izle.')
                        : s.isEmpty
                            ? const HataGorunumu('Sonuç yok')
                            : GridView.builder(
                                padding: const EdgeInsets.fromLTRB(16, 4, 16, 24),
                                gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(
                                  maxCrossAxisExtent: 420,
                                  childAspectRatio: 16 / 13.5,
                                  crossAxisSpacing: 12,
                                  mainAxisSpacing: 12,
                                ),
                                itemCount: s.length,
                                itemBuilder: (_, i) => _kart(s[i]),
                              ),
          ),
        ]),
      ),
    );
  }

  Widget _kart(YtVideo v) => InkWell(
        borderRadius: BorderRadius.circular(10),
        onTap: () => youtubeOynat(context, v.id, v.baslik),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          ClipRRect(
            borderRadius: BorderRadius.circular(10),
            child: AspectRatio(
              aspectRatio: 16 / 9,
              child: Stack(fit: StackFit.expand, children: [
                Resim(v.kapak),
                if (v.sure > 0)
                  Positioned(
                    right: 6,
                    bottom: 6,
                    child: Container(
                      padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 2),
                      color: Colors.black87,
                      child: Text(_sure(v.sure), style: const TextStyle(fontSize: 11.5)),
                    ),
                  ),
              ]),
            ),
          ),
          const SizedBox(height: 6),
          Text(v.baslik, maxLines: 2, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 13.5)),
          Text([v.kanal, _izlenme(v.izlenme)].where((x) => x.isNotEmpty).join(' · '),
              maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 12, color: R.silik)),
        ]),
      );
}
