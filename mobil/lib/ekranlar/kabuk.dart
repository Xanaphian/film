// Uygulama iskeleti: telefonda alt sekme çubuğu, tablette yan menü.
// Her sekmenin kendi gezgini var; detay sayfaları sekmenin içinde açılır,
// oynatıcı ise tam ekran (kök gezginde) açılır.

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../ortak.dart';
import '../tema.dart';
import 'ana_sayfa.dart';
import 'ara.dart';
import 'indirilenler.dart';
import 'profil.dart';
import 'spor.dart';
import 'youtube.dart';

class Kabuk extends StatefulWidget {
  final Future<void> Function() profilDegistir;
  const Kabuk({super.key, required this.profilDegistir});
  @override
  State<Kabuk> createState() => _KabukState();
}

class _Sekme {
  final String ad;
  final IconData ikon, seciliIkon;
  const _Sekme(this.ad, this.ikon, this.seciliIkon);
}

const _sekmeler = [
  _Sekme('Ana sayfa', Icons.home_outlined, Icons.home),
  _Sekme('Keşfet', Icons.search, Icons.search),
  _Sekme('YouTube', Icons.smart_display_outlined, Icons.smart_display),
  _Sekme('Spor', Icons.sports_soccer_outlined, Icons.sports_soccer),
  _Sekme('İndirilenler', Icons.download_outlined, Icons.download),
  _Sekme('Profil', Icons.person_outline, Icons.person),
];

class _KabukState extends State<Kabuk> {
  int _secili = 0;
  final _gezginler = List.generate(_sekmeler.length, (_) => GlobalKey<NavigatorState>());
  final _anaSayfa = GlobalKey<AnaSayfaState>();

  Widget _kok(int i) => switch (i) {
        0 => AnaSayfa(key: _anaSayfa, kesfeteGit: () => _sec(1)),
        1 => const AraSayfasi(),
        2 => const YoutubeSayfasi(),
        3 => const SporSayfasi(),
        4 => const IndirilenlerSayfasi(),
        _ => ProfilSayfasi(profilDegistir: widget.profilDegistir),
      };

  void _sec(int i) {
    if (i == _secili) {
      // Aynı sekmeye tekrar dokununca en başa dön
      _gezginler[i].currentState?.popUntil((r) => r.isFirst);
      if (i == 0) _anaSayfa.currentState?.yenile();
    }
    setState(() => _secili = i);
  }

  @override
  Widget build(BuildContext context) {
    final yigin = IndexedStack(
      index: _secili,
      children: [
        for (var i = 0; i < _sekmeler.length; i++)
          Navigator(
            key: _gezginler[i],
            onGenerateRoute: (_) => MaterialPageRoute(builder: (_) => _kok(i)),
          ),
      ],
    );

    final govde = PopScope(
      canPop: false,
      onPopInvokedWithResult: (didPop, _) {
        if (didPop) return;
        final g = _gezginler[_secili].currentState;
        if (g != null && g.canPop()) {
          g.pop();
        } else if (_secili != 0) {
          setState(() => _secili = 0);
        } else {
          SystemNavigator.pop();
        }
      },
      child: yigin,
    );

    if (genis(context)) {
      final cokGenis = MediaQuery.sizeOf(context).width >= 1100;
      return Scaffold(
        body: Row(children: [
          NavigationRail(
            selectedIndex: _secili,
            onDestinationSelected: _sec,
            extended: cokGenis,
            minExtendedWidth: 200,
            labelType: cokGenis ? NavigationRailLabelType.none : NavigationRailLabelType.all,
            leading: Padding(
              padding: const EdgeInsets.symmetric(vertical: 16),
              child: cokGenis
                  ? const Row(children: [
                      Logo(boy: 32),
                      SizedBox(width: 10),
                      Text('Watch Naphian', style: TextStyle(fontWeight: FontWeight.w800, fontSize: 17)),
                    ])
                  : const Logo(boy: 36),
            ),
            destinations: [
              for (final s in _sekmeler)
                NavigationRailDestination(icon: Icon(s.ikon), selectedIcon: Icon(s.seciliIkon), label: Text(s.ad)),
            ],
          ),
          const VerticalDivider(width: 1, thickness: 1, color: R.kenar),
          Expanded(child: govde),
        ]),
      );
    }
    return Scaffold(
      body: govde,
      bottomNavigationBar: NavigationBar(
        selectedIndex: _secili,
        onDestinationSelected: _sec,
        height: 64,
        labelBehavior: NavigationDestinationLabelBehavior.alwaysShow,
        destinations: [
          for (final s in _sekmeler)
            NavigationDestination(icon: Icon(s.ikon, color: R.soluk), selectedIcon: Icon(s.seciliIkon), label: s.ad),
        ],
      ),
    );
  }
}
