import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:media_kit/media_kit.dart';

import 'api.dart';
import 'indirmeler.dart';
import 'ekranlar/giris.dart';
import 'ekranlar/kabuk.dart';
import 'tema.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  MediaKit.ensureInitialized();
  SystemChrome.setSystemUIOverlayStyle(const SystemUiOverlayStyle(
    statusBarColor: Colors.transparent,
    statusBarIconBrightness: Brightness.light,
    systemNavigationBarColor: R.yuzey,
  ));
  Api.i.oturum = await Oturum.yukle();
  if (const bool.fromEnvironment('ONIZLEME')) {
    // tasarım önizlemesi (yerel vekil oturumu kendisi ekler); uygulamada kapalı
    Api.i.oturum
      ..erisimTamam = true
      ..jeton = 'onizleme'
      ..profil = const int.fromEnvironment('PROFIL', defaultValue: 1);
  }
  unawaited(Indirmeler.i.yukle());
  runApp(const Uygulama());
}

class Uygulama extends StatefulWidget {
  const Uygulama({super.key});
  @override
  State<Uygulama> createState() => _UygulamaState();
}

class _UygulamaState extends State<Uygulama> {
  final _gezgin = GlobalKey<NavigatorState>();
  StreamSubscription<void>? _dinle;
  bool _profilSec = false; // "Profil değiştir"e basıldı: tek profil de olsa seçim ekranı açılır

  @override
  void initState() {
    super.initState();
    // Oturum düşerse (401) giriş ekranına dön
    _dinle = Api.i.oturumDustu.stream.listen((_) {
      setState(() {});
      _gezgin.currentState?.popUntil((r) => r.isFirst);
    });
  }

  @override
  void dispose() {
    _dinle?.cancel();
    super.dispose();
  }

  bool get _hazir => Api.i.oturum.erisimTamam && Api.i.oturum.jeton.isNotEmpty && Api.i.oturum.profil != 0;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Watch Naphian',
      debugShowCheckedModeBanner: false,
      theme: tema(),
      navigatorKey: _gezgin,
      home: _hazir
          ? Kabuk(key: ValueKey(Api.i.oturum.profil), profilDegistir: _profilDegistir)
          : Giris(profilSec: _profilSec, tamam: () => setState(() => _profilSec = false)),
    );
  }

  Future<void> _profilDegistir() async {
    Api.i.oturum.profil = 0;
    await Api.i.oturum.kaydet();
    setState(() => _profilSec = Api.i.oturum.jeton.isNotEmpty);
  }
}
