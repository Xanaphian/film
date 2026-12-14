// iPhone simülatöründe çalışır (ios.yml): uygulama açılıyor mu, oynatıcı MKV içindeki
// HEVC görüntüyü ve AC3 sesi gerçekten oynatıyor mu.
import 'package:flutter/material.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:media_kit/media_kit.dart';
import 'package:media_kit_video/media_kit_video.dart';
import 'package:media_kit_video/media_kit_video.dart';
import 'package:watch_naphian/main.dart' as uygulama;

const _video = String.fromEnvironment('VIDEO');

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('uygulama açılır, giriş ekranı gelir', (t) async {
    await uygulama.main();
    await t.pump(const Duration(seconds: 3));
    expect(find.textContaining('şifre', findRichText: true, skipOffstage: false), findsWidgets);
  });

  testWidgets('oynatıcı MKV, HEVC ve AC3 oynatır', (t) async {
    MediaKit.ensureInitialized();
    final p = Player(configuration: const PlayerConfiguration(logLevel: MPVLogLevel.v));
    final gunluk = <String>[];
    p.stream.log.listen((l) => gunluk.add('[${l.prefix}] ${l.text.trim()}'));
    // derleme makinesinde ses aygıtı yok: ses çözülür ama çalınmaz
    await (p.platform as dynamic).setProperty('ao', 'null');
    final c = VideoController(p);
    await t.pumpWidget(MaterialApp(home: Video(controller: c)));
    await p.open(Media(_video));
    for (var i = 0; i < 80 && p.state.position < const Duration(seconds: 2); i++) {
      await t.pump(const Duration(milliseconds: 500));
    }
    final d = p.state;
    final durum = 'konum ${d.position} süre ${d.duration} oynuyor ${d.playing} bekliyor ${d.buffering} en ${d.width} '
        'hwdec ${await (p.platform as dynamic).getProperty('hwdec-current')} '
        'görüntü ${d.tracks.video.map((v) => v.codec).toList()} ses ${d.tracks.audio.map((a) => a.codec).toList()}';
    final son = gunluk.where((g) => !g.contains('Setting option') && !g.contains('Set property')).toList();
    final ozet = '$durum\n${son.skip(son.length > 40 ? son.length - 40 : 0).join('\n')}';
    expect(d.position, greaterThanOrEqualTo(const Duration(seconds: 2)), reason: ozet);
    expect(d.width, 640, reason: ozet);
    expect(d.tracks.video.map((v) => v.codec), contains('hevc'), reason: ozet);
    expect(d.tracks.audio.map((a) => a.codec), contains('ac3'), reason: ozet);
    debugPrint('OYNATTI $durum');
    await p.dispose();
  }, skip: _video.isEmpty);
}
