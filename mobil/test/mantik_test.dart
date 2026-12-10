// Sunucu JSON'u ve dosya seçimi (masaüstündeki play.rs testleriyle aynı durumlar).

import 'package:flutter_test/flutter_test.dart';
import 'package:watch_naphian/modeller.dart';
import 'package:watch_naphian/servis.dart';

TbDosya f(int id, String ad, int boyut) => TbDosya(id, ad, ad, boyut);

void main() {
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
}
