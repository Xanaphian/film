// Profil ve ayarlar: profil değiştir, altyazı dilleri, çıkış.

import 'package:flutter/material.dart';

import '../api.dart';
import '../ortak.dart';
import '../tema.dart';

const _diller = [
  ('tur', 'Türkçe'),
  ('eng', 'İngilizce'),
  ('ger', 'Almanca'),
  ('fre', 'Fransızca'),
  ('spa', 'İspanyolca'),
  ('ara', 'Arapça'),
  ('rus', 'Rusça'),
];

class ProfilSayfasi extends StatefulWidget {
  final Future<void> Function() profilDegistir;
  const ProfilSayfasi({super.key, required this.profilDegistir});
  @override
  State<ProfilSayfasi> createState() => _ProfilSayfasiState();
}

class _ProfilSayfasiState extends State<ProfilSayfasi> {
  Oturum get _o => Api.i.oturum;

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 640),
            child: ListView(padding: const EdgeInsets.all(16), children: [
              const Row(children: [
                Logo(boy: 40),
                SizedBox(width: 12),
                Text('Watch Naphian', style: TextStyle(fontSize: 24, fontWeight: FontWeight.w800)),
              ]),
              const SizedBox(height: 6),
              Text('Hesap: ${_o.kullanici}', style: const TextStyle(color: R.soluk)),
              const SizedBox(height: 20),
              _kutu([
                ListTile(
                  leading: const Icon(Icons.switch_account),
                  title: const Text('Profil değiştir'),
                  onTap: widget.profilDegistir,
                ),
              ]),
              const SizedBox(height: 16),
              const Padding(
                padding: EdgeInsets.fromLTRB(4, 0, 4, 8),
                child: Text('Altyazı dilleri', style: TextStyle(fontWeight: FontWeight.w700)),
              ),
              const Padding(
                padding: EdgeInsets.fromLTRB(4, 0, 4, 10),
                child: Text('İzlerken bu dillerdeki altyazılar indirilir. Türkçe varsa kendiliğinden açılır.',
                    style: TextStyle(color: R.silik, fontSize: 12.5)),
              ),
              Wrap(spacing: 8, runSpacing: 8, children: [
                for (final (k, ad) in _diller)
                  FilterChip(
                    label: Text(ad, style: TextStyle(color: _o.altyaziDilleri.contains(k) ? R.bg : R.metin)),
                    selected: _o.altyaziDilleri.contains(k),
                    onSelected: (v) async {
                      setState(() {
                        if (v) {
                          if (_o.altyaziDilleri.length < 6) _o.altyaziDilleri.add(k);
                        } else if (_o.altyaziDilleri.length > 1) {
                          _o.altyaziDilleri.remove(k);
                        }
                      });
                      await _o.kaydet();
                    },
                  ),
              ]),
              const SizedBox(height: 24),
              _kutu([
                ListTile(
                  leading: const Icon(Icons.logout, color: R.tehlike),
                  title: const Text('Çıkış yap'),
                  onTap: () async {
                    final evet = await showDialog<bool>(
                      context: context,
                      useRootNavigator: true,
                      builder: (c) => AlertDialog(
                        title: const Text('Çıkış yapılsın mı?'),
                        actions: [
                          TextButton(onPressed: () => Navigator.pop(c, false), child: const Text('Vazgeç')),
                          FilledButton(onPressed: () => Navigator.pop(c, true), child: const Text('Çıkış yap')),
                        ],
                      ),
                    );
                    if (evet == true) {
                      await Api.i.cikisYap();
                      await widget.profilDegistir();
                    }
                  },
                ),
              ]),
              const SizedBox(height: 24),
              const Text('Sunucu: $sunucu', style: TextStyle(color: R.silik, fontSize: 12)),
            ]),
          ),
        ),
      ),
    );
  }

  Widget _kutu(List<Widget> c) => Container(
        decoration: BoxDecoration(color: R.yuzey, borderRadius: BorderRadius.circular(14), border: Border.all(color: R.kenar)),
        child: Column(children: c),
      );
}
