// Giriş akışı (masaüstündeki social.rs `gate`): erişim şifresi → hesap
// (giriş yap / hesap oluştur) → profil seçimi.

import 'package:flutter/material.dart';

import '../api.dart';
import '../modeller.dart';
import '../ortak.dart';
import '../tema.dart';

class Giris extends StatefulWidget {
  final VoidCallback tamam;

  /// Profil değiştirmek için açıldı: tek profil varken de sorulur (yoksa yenisi eklenemezdi)
  final bool profilSec;
  const Giris({super.key, required this.tamam, this.profilSec = false});
  @override
  State<Giris> createState() => _GirisState();
}

class _GirisState extends State<Giris> {
  final _erisim = TextEditingController();
  final _kullanici = TextEditingController();
  final _sifre = TextEditingController();
  final _sifre2 = TextEditingController();
  bool _kayit = false;
  bool _mesgul = false;
  String? _hata;

  List<Profil>? _profiller;
  int _azami = 5;

  Oturum get _o => Api.i.oturum;

  @override
  void initState() {
    super.initState();
    if (_o.erisimTamam && _o.jeton.isNotEmpty) _hesapYukle();
  }

  Future<void> _calis(Future<void> Function() f) async {
    setState(() {
      _mesgul = true;
      _hata = null;
    });
    try {
      await f();
    } catch (e) {
      _hata = e.toString();
    }
    if (mounted) setState(() => _mesgul = false);
  }

  Future<void> _hesapYukle() => _calis(() async {
        final v = await Api.i.get('/api/me') as Map<String, dynamic>;
        _profiller = ((v['profiles'] ?? []) as List).map((e) => Profil.oku(e as Map<String, dynamic>)).toList();
        _azami = (v['max_profiles'] as num? ?? 5).toInt();
        _o.kullanici = (v['username'] ?? _o.kullanici) as String;
        // Tek profil varsa doğrudan onunla gir
        if (_profiller!.length == 1 && !widget.profilSec) await _profilSec(_profiller!.first);
      });

  Future<void> _profilSec(Profil p) async {
    _o.profil = p.id;
    await _o.kaydet();
    widget.tamam();
  }

  @override
  Widget build(BuildContext context) {
    Widget icerik;
    if (!_o.erisimTamam) {
      icerik = _erisimSayfasi();
    } else if (_o.jeton.isEmpty) {
      icerik = _hesapSayfasi();
    } else if (_profiller == null) {
      icerik = _hata != null
          ? HataGorunumu(_hata!, tekrar: _hesapYukle)
          : const Yukleniyor(metin: 'Hesabın yükleniyor');
    } else {
      icerik = _profilSayfasi();
    }
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(24),
            child: ConstrainedBox(constraints: const BoxConstraints(maxWidth: 520), child: icerik),
          ),
        ),
      ),
    );
  }

  Widget _marka(String alt) => Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        const Row(children: [
          Logo(boy: 44),
          SizedBox(width: 12),
          Text('Watch Naphian', style: TextStyle(fontSize: 30, fontWeight: FontWeight.w800)),
        ]),
        const SizedBox(height: 8),
        Text(alt, style: const TextStyle(color: R.soluk, fontSize: 15)),
        const SizedBox(height: 24),
      ]);

  Widget _hataYazisi() => _hata == null
      ? const SizedBox.shrink()
      : Padding(
          padding: const EdgeInsets.only(top: 10),
          child: Text(_hata!, style: const TextStyle(color: R.tehlike)),
        );

  Widget _dugme(String yazi, VoidCallback f) => Padding(
        padding: const EdgeInsets.only(top: 18),
        child: Row(children: [
          FilledButton(onPressed: _mesgul ? null : f, child: Text(yazi)),
          if (_mesgul) ...[
            const SizedBox(width: 16),
            const SizedBox(width: 22, height: 22, child: CircularProgressIndicator(strokeWidth: 2.5)),
          ],
        ]),
      );

  Widget _erisimSayfasi() {
    void gonder() {
      final s = _erisim.text.trim();
      if (s.isEmpty) return;
      _calis(() => Api.i.erisimKontrol(s));
    }

    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      _marka('Devam etmek için giriş şifresini yaz'),
      TextField(
        controller: _erisim,
        obscureText: true,
        autofocus: true,
        decoration: const InputDecoration(labelText: 'Giriş şifresi'),
        onSubmitted: (_) => gonder(),
      ),
      _hataYazisi(),
      _dugme('Devam', gonder),
    ]);
  }

  Widget _hesapSayfasi() {
    void gonder() {
      final u = _kullanici.text.trim();
      final p = _sifre.text;
      if (u.length < 3 || p.length < 6) {
        setState(() => _hata = 'Kullanıcı adı en az 3, şifre en az 6 karakter olmalı');
        return;
      }
      if (_kayit && p != _sifre2.text) {
        setState(() => _hata = 'Şifreler aynı değil');
        return;
      }
      _calis(() async {
        if (_kayit) {
          await Api.i.kayitOl(u, p);
        } else {
          await Api.i.girisYap(u, p);
        }
        _hata = null;
        await _hesapYukle();
      });
    }

    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      _marka(_kayit ? 'Kendine bir hesap oluştur' : 'Hesabına giriş yap'),
      Wrap(spacing: 8, children: [
        ChoiceChip(
          label: Text('Giriş yap', style: TextStyle(color: !_kayit ? R.bg : R.metin)),
          selected: !_kayit,
          onSelected: (_) => setState(() {
            _kayit = false;
            _hata = null;
          }),
        ),
        ChoiceChip(
          label: Text('Hesap oluştur', style: TextStyle(color: _kayit ? R.bg : R.metin)),
          selected: _kayit,
          onSelected: (_) => setState(() {
            _kayit = true;
            _hata = null;
          }),
        ),
      ]),
      const SizedBox(height: 16),
      TextField(
        controller: _kullanici,
        autocorrect: false,
        decoration: const InputDecoration(labelText: 'Kullanıcı adı'),
        textInputAction: TextInputAction.next,
      ),
      const SizedBox(height: 12),
      TextField(
        controller: _sifre,
        obscureText: true,
        decoration: const InputDecoration(labelText: 'Şifre'),
        onSubmitted: _kayit ? null : (_) => gonder(),
      ),
      if (_kayit) ...[
        const SizedBox(height: 12),
        TextField(
          controller: _sifre2,
          obscureText: true,
          decoration: const InputDecoration(labelText: 'Şifre (tekrar)'),
          onSubmitted: (_) => gonder(),
        ),
        const SizedBox(height: 8),
        const Text('En az 3 karakterlik kullanıcı adı, en az 6 karakterlik şifre',
            style: TextStyle(color: R.silik, fontSize: 12)),
      ],
      _hataYazisi(),
      _dugme(_kayit ? 'Hesap oluştur' : 'Giriş yap', gonder),
      const SizedBox(height: 12),
      Align(
        alignment: Alignment.centerLeft,
        child: TextButton(
          onPressed: () async {
            _o.erisimTamam = false;
            await _o.kaydet();
            setState(() => _hata = null);
          },
          child: const Text('Giriş şifresini tekrar gir', style: TextStyle(color: R.soluk)),
        ),
      ),
    ]);
  }

  Widget _profilSayfasi() {
    final p = _profiller!;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      _marka('Kim izliyor?'),
      Wrap(
        spacing: 18,
        runSpacing: 18,
        children: [
          for (final x in p) _profilKarti(x),
          if (p.length < _azami)
            _yuvarlak(
              const Icon(Icons.add, size: 34, color: R.soluk),
              R.yuzey2,
              'Profil ekle',
              _profilEkle,
            ),
        ],
      ),
      _hataYazisi(),
      const SizedBox(height: 28),
      Align(
        alignment: Alignment.centerLeft,
        child: TextButton.icon(
          onPressed: () async {
            await Api.i.cikisYap();
            setState(() => _profiller = null);
          },
          icon: const Icon(Icons.logout, color: R.soluk, size: 18),
          label: Text('Çıkış yap (${_o.kullanici})', style: const TextStyle(color: R.soluk)),
        ),
      ),
    ]);
  }

  Widget _profilKarti(Profil x) {
    final harf = x.ad.isEmpty ? '?' : x.ad.characters.first.toUpperCase();
    final ic = x.avatar != null
        ? ClipOval(child: Resim(Api.mutlak(x.avatar!), en: 84, boy: 84))
        : Text(harf, style: const TextStyle(fontSize: 34, fontWeight: FontWeight.w800, color: Colors.white));
    return _yuvarlak(ic, R.profilRengi(x.renk), x.ad, () => _profilSec(x));
  }

  Widget _yuvarlak(Widget ic, Color renk, String ad, VoidCallback f) => InkWell(
        borderRadius: BorderRadius.circular(16),
        onTap: _mesgul ? null : f,
        child: SizedBox(
          width: 96,
          child: Column(children: [
            Container(
              width: 84,
              height: 84,
              alignment: Alignment.center,
              decoration: BoxDecoration(color: renk, shape: BoxShape.circle),
              child: ic,
            ),
            const SizedBox(height: 8),
            Text(ad, maxLines: 1, overflow: TextOverflow.ellipsis, textAlign: TextAlign.center),
          ]),
        ),
      );

  Future<void> _profilEkle() async {
    final ad = TextEditingController();
    final sonuc = await showDialog<String>(
      context: context,
      builder: (c) => AlertDialog(
        title: const Text('Yeni profil'),
        content: TextField(
          controller: ad,
          autofocus: true,
          maxLength: 20,
          decoration: const InputDecoration(labelText: 'Profil adı'),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(c), child: const Text('Vazgeç')),
          FilledButton(onPressed: () => Navigator.pop(c, ad.text.trim()), child: const Text('Oluştur')),
        ],
      ),
    );
    if (sonuc == null || sonuc.isEmpty) return;
    await _calis(() async {
      final v = await Api.i.post('/api/profiles', {'name': sonuc, 'color': _profiller!.length % 8, 'is_kid': false});
      _profiller = [..._profiller!, Profil.oku(v as Map<String, dynamic>)];
    });
  }
}
