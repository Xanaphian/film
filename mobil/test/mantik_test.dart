// Sunucu JSON'u ve dosya seçimi (masaüstündeki play.rs testleriyle aynı durumlar).

import 'package:flutter_test/flutter_test.dart';
import 'package:watch_naphian/api.dart';
import 'package:watch_naphian/modeller.dart';
import 'package:watch_naphian/servis.dart';

TbDosya f(int id, String ad, int boyut) => TbDosya(id, ad, ad, boyut);

void main() {
  test('jenerik son konuşmadan bulunur, reklam satırı sayılmaz', () {
    const srt = '1\r\n00:00:01,000 --> 00:00:02,500\r\nMerhaba\r\n\r\n'
        '2\r\n00:41:10,200 --> 00:41:12,750\r\nSon söz.\r\n\r\n'
        '3\r\n00:43:00,000 --> 00:43:04,000\r\nSubtitles by OpenSubtitles.org\r\n';
    expect(sonKonusma(srt), closeTo(41 * 60 + 12.75, 0.001));
    expect(sonKonusma(''), isNull);
    final sure = 44 * 60.0;
    expect(jenerikBasi(sure, const [], 41 * 60 + 12.75), closeTo(41 * 60 + 15.75, 0.001));
    expect(jenerikBasi(sure, const [], 10 * 60), sure - 240);
    expect(jenerikBasi(sure, const [], null), sure - 20);
    expect(jenerikBasi(sure, [Segment('ed', 2500, 2600)], null), 2500);
    expect(jenerikBasi(200, const [], null), isNull);
  });

  test('YouTube yayını geçmişte kaynak olarak tutulur', () {
    final k = Kaynakli.youtube('029AvqTwTcI', 'Çukur 1. Bölüm');
    expect(k.youtubeId, '029AvqTwTcI');
    expect(Kaynakli.oku({'hash': 'a' * 40}).youtubeId, isNull);
  });

  test('bölüm dosyası seçilir', () {
    final d = [
      f(0, 'Show.S01E01.1080p.mkv', 900),
      f(1, 'Show.S01E02.1080p.mkv', 800),
      f(2, 'Show.S01E10.1080p.mkv', 950),
      f(3, 'sample.mkv', 10),
    ];
    expect(dosyaSec(d, Hedef(baslik: '', sezon: 1, bolum: 2), null)!.id, 1);
    expect(dosyaSec(d, Hedef(baslik: '', sezon: 1, bolum: 1), null)!.id, 0);
  });

  test('filmde en büyük video', () {
    final d = [f(0, 'Movie.mkv', 50000), f(1, 'Movie.srt', 10), f(2, 'Extras.mkv', 900)];
    expect(dosyaSec(d, Hedef(baslik: ''), null)!.id, 0);
  });

  test('anime paketinde mutlak numara', () {
    final d = [
      f(0, 'One Piece/[AT] One Piece - 0007 [1080p].mkv', 500),
      f(1, 'One Piece/[AT] One Piece - 0054 [1080p].mkv', 400),
    ];
    final h = Hedef(baslik: '', sezon: 4, bolum: 7, kitsu: '12', kitsuBolum: 54);
    expect(dosyaSec(d, h, null)!.id, 1);
  });

  test('hedef JSON gidiş-dönüş ve anahtar', () {
    final h = Hedef(baslik: 'Ayla', imdb: 'tt1', sezon: 1, bolum: 2);
    final g = Hedef.oku(h.json);
    expect(g.anahtar, 'tt1:1:2');
    final a = Hedef(baslik: 'X', kitsu: '7', kitsuBolum: 3);
    expect(Hedef.oku(a.json).anahtar, 'kitsu:7:3');
    expect(a.json['kitsu'], ['7', 3]);
  });

  test('dublaj seçimi geçmişte saklanır, CAM dublaj sayılmaz', () {
    final g = GecmisKaydi(
        anahtar: 'tt1', metaId: 'tt1', tur: 'movie', stype: 'movie', baslik: 'A', hash: 'h', kaynakBaslik: 'k', sesDili: 'tr');
    expect(GecmisKaydi.oku(g.json).hedef.dublaj, isTrue);
    g.sesDili = null;
    expect(g.json.containsKey('ses_dili'), isFalse);
    expect(Hedef(baslik: 'A', turkce: true, sesDili: 'tr').dublaj, isFalse);
    expect(Kaynakli.oku({'hash': 'a', 'audio_tr': true, 'tags': <String>[]}).dublajli, isTrue);
    expect(Kaynakli.oku({'hash': 'a', 'audio_tr': true, 'tags': ['CAM']}).dublajli, isFalse);
    expect(sesKodlari('ja'), ['ja', 'jpn']);
    expect(sesKodlari('xx'), ['xx']);
  });

  test('önizleme Rust enum biçiminde', () {
    final p = Onizleme(id: 'tt1', tur: Tur.series, stype: 'series', ad: 'A');
    expect(p.json['kind'], 'Series');
    expect(Onizleme.oku(p.json).tur, Tur.series);
    expect(Kaynak.dil('tr').json, {'Lang': 'tr'});
    expect(Kaynak.top.json, 'Top');
  });

  test('altyazı adı', () {
    expect(altyaziAdi('tt1-s1e2.tur.0.srt'), 'Türkçe 1');
    expect(altyaziDili('tt1.eng.1.srt'), 'eng');
  });

  test('kimlikli altyazı adı (kayma hafızası)', () {
    final a = altyaziParcalari('tt1-s1e2.tur.1.0123456789abcdef.srt');
    expect(a.dil, 'tur');
    expect(a.sira, 1);
    expect(a.kimlik, '0123456789abcdef');
    expect(altyaziAdi('tt1-s1e2.tur.1.0123456789abcdef.srt'), 'Türkçe 2');
    expect(altyaziParcalari('tt1.eng.0.srt').kimlik, isNull);
  });

  test('altyazılıda yapımın kendi sesi: kopya ve iz seçimi', () {
    Kaynakli k(List<String> s) => Kaynakli.oku({'hash': 'a', 'sesler': s});
    expect(k(['ru']).orijinalOlabilir('de'), isFalse);
    expect(k(['de', 'ru']).orijinalOlabilir('de'), isTrue);
    expect(k(['*', 'ru']).orijinalOlabilir('de'), isTrue);
    expect(k([]).orijinalOlabilir('de'), isTrue);
    expect(Kaynakli.oku({'hash': 'a'}).orijinalOlabilir('de'), isTrue); // eski sunucu
    expect(sesVar('de', ['rus', 'ger']), isTrue);
    expect(sesVar('de', ['rus', 'eng']), isFalse);
    expect(sesVar('de', ['rus', '']), isTrue);
  });

  group('yapay zekâ çevirisi', () {
    String iki(int x) => '$x'.padLeft(2, '0');
    final srt = [
      for (var i = 0; i < 200; i++)
        '${i + 1}\r\n00:${iki(i ~/ 60)}:${iki(i % 60)},000 --> 00:${iki(i ~/ 60)}:${iki(i % 60)},900\r\nline $i\r\n\r\n',
    ].join();

    test('izlenen yerden başlar, geçici hatada yeniden dener, yabancı satır göstermez', () async {
      final satirlar = srtSatirlari(srt);
      expect(satirlar.length, 200);
      final sira = <String>[];
      final denenen = <String, int>{};
      final ciktilar = <String>[];
      await altyaziCevir(
        satirlar: satirlar,
        konum: () => 130,
        surer: () => true,
        ara: Duration.zero,
        cevir: (l, _) async {
          final n = denenen.update(l.first, (x) => x + 1, ifAbsent: () => 1);
          if (n == 1) throw ApiHata('Sunucu meşgul', 502);
          sira.add(l.first);
          return [for (final x in l) x.replaceAll('line', 'satır')];
        },
        guncelle: (m, bitti) => ciktilar.add(srtYaz(satirlar, m)),
      );
      expect(sira.take(3), contains('line 120'));
      expect(ciktilar.any((c) => c.contains('line')), isFalse);
      expect(srtSatirlari(ciktilar.last).length, 200);
    });

    test('günlük sınırda durur', () async {
      var n = 0;
      await expectLater(
        altyaziCevir(
          satirlar: srtSatirlari(srt),
          konum: () => 0,
          surer: () => true,
          ara: Duration.zero,
          cevir: (l, _) async {
            n++;
            throw ApiHata('Bugünlük yapay zekâ sınırına ulaştın', 429);
          },
          guncelle: (_, __) {},
        ),
        throwsA(isA<ApiHata>()),
      );
      expect(n, lessThanOrEqualTo(3));
    });
  });

  test('dublaja daha iyi görüntü: telefonda 4K değil, 1080p seçilir', () {
    Kaynakli k(String h, String ad, List<String> e, {bool tr = false}) =>
        Kaynakli(hash: h, baslik: ad, onbellekte: true, koken: '', etiketler: e, sesTr: tr ? true : null, puan: 100);
    final dub = k('d', 'Film.720p.TR-Dublaj', ['720p'], tr: true);
    final l = [
      dub,
      k('u', 'Film.2160p.HDR', ['4K', 'HDR']),
      k('f', 'Film.1080p.BluRay', ['1080p']),
      k('s', 'Film.480p', ['SD']),
    ];
    expect(goruntuKopyasi(l, dub)?.hash, 'f');
    // dublaj zaten 1080p ise telefonda daha iyisi yok
    expect(goruntuKopyasi(l, k('d2', 'Film.1080p.TR', ['1080p'], tr: true)), isNull);
  });

  test('resmî Türkçe bölümün kaydı siteyle aynı anahtarda durur ve korunur', () {
    Onizleme p(Tur t) => Onizleme(id: 'tt1', tur: t, stype: 'series', ad: 'Dizi');
    ResmiVideo v(Object? kart) => ResmiVideo.oku({'id': 'abc', 'ad': '2. bölüm', 'kanal': 'K', 'sezon': 1, 'bolum': 2, 'kart': kart});
    final k = resmiKayit(p(Tur.series), v([1, 3]), imdbId: 'tt1', tek: false);
    expect((k.anahtar, k.sezon, k.bolum, k.hash, k.resmi), ('tt1:1:3', 1, 3, 'yt:abc', 'abc'));
    expect(resmiKayit(p(Tur.series), v(null), imdbId: 'tt1', tek: true).anahtar, 'yt:abc');
    expect(resmiKayit(p(Tur.movie), v(null), imdbId: 'tt9', tek: true).anahtar, 'tt9');
    expect(resmiKayit(p(Tur.movie), v(null), imdbId: 'tt9', tek: false).anahtar, 'yt:abc');
    expect(GecmisKaydi.oku(k.json).resmi, 'abc');
    expect(GecmisKaydi.oku({'key': 'a'}).json.containsKey('resmi'), isFalse);
  });
}
