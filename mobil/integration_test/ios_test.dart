// iPhone simülatöründe çalışır (ios.yml): uygulama açılıyor mu, oynatıcı MKV içindeki
// HEVC görüntüyü ve AC3 sesi gerçekten oynatıyor mu.
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:media_kit/media_kit.dart';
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
    final p = Player();
    final hatalar = <String>[];
    p.stream.error.listen(hatalar.add);
    await p.open(Media(_video));
    for (var i = 0; i < 60 && p.state.position < const Duration(seconds: 2); i++) {
      await Future<void>.delayed(const Duration(milliseconds: 500));
    }
    // derleme makinesinde ses aygıtı yok: yalnız o hata sayılmaz
    expect(hatalar.where((h) => !h.contains('audio device')), isEmpty);
    expect(p.state.position, greaterThanOrEqualTo(const Duration(seconds: 2)));
    expect(p.state.tracks.video.where((v) => v.codec == 'hevc'), isNotEmpty);
    expect(p.state.tracks.audio.where((a) => a.codec == 'ac3'), isNotEmpty);
    expect(p.state.width, 640);
    await p.dispose();
  }, skip: _video.isEmpty);
}
