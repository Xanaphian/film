// Profil ve ayarlar: profil değiştir, altyazı dilleri ve görünümü, çıkış.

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
              const Padding(
                padding: EdgeInsets.fromLTRB(4, 0, 4, 4),
                child: Text('Altyazı görünümü', style: TextStyle(fontWeight: FontWeight.w700)),
              ),
              const Padding(
                padding: EdgeInsets.fromLTRB(4, 0, 4, 6),
                child: Text('İzlerken altyazı menüsünden de değiştirebilirsin.',
                    style: TextStyle(color: R.silik, fontSize: 12.5)),
              ),
              Row(children: [
                const SizedBox(width: 70, child: Text('Boyut')),
                Expanded(
                  child: Slider(
                    value: _o.altyaziBoyut,
                    min: 0.5,
                    max: 2.5,
                    divisions: 40,
                    onChanged: (v) => setState(() => _o.altyaziBoyut = double.parse(v.toStringAsFixed(2))),
                    onChangeEnd: (_) => _o.kaydet(),
                  ),
                ),
                SizedBox(width: 52, child: Text('%${(_o.altyaziBoyut * 100).round()}', textAlign: TextAlign.end)),
              ]),
              Row(children: [
                const SizedBox(width: 70, child: Text('Konum')),
                Expanded(
                  child: Slider(
                    value: _o.altyaziKonum.toDouble(),
                    min: 0,
                    max: 45,
                    divisions: 45,
                    onChanged: (v) => setState(() => _o.altyaziKonum = v.round()),
                    onChangeEnd: (_) => _o.kaydet(),
                  ),
                ),
                SizedBox(
                    width: 52,
                    child: Text(_o.altyaziKonum == 0 ? 'En alt' : '%${_o.altyaziKonum}', textAlign: TextAlign.end)),
              ]),
              // önizleme
              Container(
                height: 120,
                margin: const EdgeInsets.only(top: 4),
                decoration: BoxDecoration(
                  borderRadius: BorderRadius.circular(12),
                  gradient: const LinearGradient(
                      begin: Alignment.topCenter,
                      end: Alignment.bottomCenter,
                      colors: [Color(0xFF465C78), Color(0xFF12141A)]),
                ),
                alignment: Alignment.bottomCenter,
                padding: EdgeInsets.only(bottom: 10 + 80 * _o.altyaziKonum / 100),
                child: Text('Yüzünü bile görmemiştin.',
                    style: TextStyle(
                        fontSize: 14 * _o.altyaziBoyut,
                        color: Colors.white,
                        backgroundColor: const Color(0xaa000000),
                        height: 1.4)),
              ),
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
