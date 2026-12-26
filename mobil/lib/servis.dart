// Uygulamanın kullandığı sunucu işleri: katalog, detay, kaynak, TorBox izleme
// akışı (src/play.rs), altyazı, izleme geçmişi, YouTube ve spor.

import 'dart:typed_data';

import 'package:http/http.dart' as http;

import 'api.dart';
import 'modeller.dart';

final _api = Api.i;

// ---------------------------------------------------------------- katalog

Future<List<Onizleme>> akis(Tur tur, Kaynak src, {int atla = 0}) async {
  final v = await _api.cekirdek('katalog/feed', {'kind': tur.json, 'src': src.json, 'skip': atla});
  return (v as List).map((e) => Onizleme.oku(e as Map<String, dynamic>)).toList();
}

Future<List<Onizleme>> ara(Tur tur, String q) async {
  final v = await _api.cekirdek('katalog/catalog', {'kind': tur.json, 'query': q});
  return (v as List).map((e) => Onizleme.oku(e as Map<String, dynamic>)).toList();
}

Future<Detay> detay(Onizleme p) async {
  final v = await _api.cekirdek('katalog/meta', {'preview': p.json});
  return Detay.oku(v as Map<String, dynamic>);
}

Future<Ekler?> ekler(int tmdbId, bool dizi) async {
  try {
    final v = await _api.cekirdek('tmdb/extras', {'id': tmdbId, 'tv': dizi});
    return Ekler.oku(v as Map<String, dynamic>);
  } catch (_) {
    return null;
  }
}

/// Kaynaklar ve uyarılar. Türk yapımlarında yalnızca Türkçe sesli olanlar;
/// dublaj seçiliyse dublajlılar, altyazılıda başka dile dublajlı olmayanlar önce.
Future<(List<Kaynakli>, List<String>)> kaynaklar(Hedef h) async {
  final v = await _api.cekirdek('kaynak/bul', {'target': h.json}, sure: const Duration(seconds: 90));
  final l = v as List;
  var liste = (l[0] as List).map((e) => Kaynakli.oku(e as Map<String, dynamic>)).toList();
  final uyarilar = l.length > 1 ? (l[1] as List).whereType<String>().toList() : <String>[];
  if (h.turkce) {
    liste = liste.where((s) => s.sesTr != false).toList();
    liste.sort((a, b) {
      final at = a.sesTr == true, bt = b.sesTr == true;
      if (at != bt) return at ? -1 : 1;
      return a.karsilastir(b);
    });
  } else {
    liste.sort((a, b) {
      if (h.dublaj) {
        if (a.dublajli != b.dublajli) return a.dublajli ? -1 : 1;
      } else if (a.onbellekte == b.onbellekte) {
        final ao = a.orijinalOlabilir(h.sesDili), bo = b.orijinalOlabilir(h.sesDili);
        if (ao != bo) return ao ? -1 : 1;
      }
      return a.karsilastir(b);
    });
  }
  return (liste, uyarilar);
}

/// Ses dili belli değilse yapımın kendi dilini bulup yazar: altyazılı izlemede hep o çalar.
Future<void> sesDiliniBelirle(Hedef h) async {
  if (h.turkce || h.sesDili != null) return;
  if (h.kitsu != null) {
    h.sesDili = 'ja';
    return;
  }
  final imdb = h.imdb;
  if (imdb == null) return;
  try {
    final dizi = h.sezon != null;
    final id = await _api.cekirdek('tmdb/find_imdb', {'imdb': imdb, 'tv': dizi});
    if (id is! int) return;
    final d = (await ekler(id, dizi))?.orijinalDil ?? '';
    if (d == 'tr') {
      h.turkce = true;
    } else if (d.length == 2 && d != 'xx') {
      h.sesDili = d;
    }
  } catch (_) {}
}

/// Videoda beklenen dilde ses var mı (sunucu dosyanın başını okur)? Öğrenilemezse true.
Future<bool> sesUygun(String url, Hedef h) async {
  final dil = h.sesDili;
  if (h.turkce || dil == null) return true;
  try {
    final r = await _api.post('/api/ses/izler', {'url': url}, sure: const Duration(seconds: 8));
    return sesVar(dil, ((r as Map)['diller'] as List).map((e) => '$e'));
  } catch (_) {
    return true;
  }
}

/// Kaynağı izlemeye hazırlar; kopyada beklenen ses yoksa sıradaki uygun kopyayı dener.
/// Hiçbirinde yoksa ilk seçilen kopya döner ve `uygun` false olur.
Future<({Hazirlik hz, Kaynakli kaynak, bool uygun})> uygunKopyaHazirla(
    Hedef h, Kaynakli ilk, void Function(String) durum, Iptal iptal,
    {bool altyaziBekle = true}) async {
  await sesDiliniBelirle(h);
  final ilkHz = await izlemeyeHazirla(h, ilk, durum, iptal, altyaziBekle: altyaziBekle);
  if (await sesUygun(ilkHz.url, h)) return (hz: ilkHz, kaynak: ilk, uygun: true);
  durum(h.dublaj ? 'Bu kopyada Türkçe ses yok, başkası aranıyor…' : 'Bu kopyada yapımın kendi sesi yok, başkası aranıyor…');
  try {
    final (l, _) = await kaynaklar(h);
    final adaylar = l.where((k) => k.onbellekte && k.hash != ilk.hash && (h.dublaj ? k.dublajli : k.orijinalOlabilir(h.sesDili)));
    for (final k in adaylar.take(3)) {
      if (iptal.iptal) break;
      try {
        final hz = await izlemeyeHazirla(h, k, durum, iptal, altyaziBekle: altyaziBekle);
        if (await sesUygun(hz.url, h)) return (hz: hz, kaynak: k, uygun: true);
      } catch (_) {}
    }
  } catch (_) {}
  return (hz: ilkHz, kaynak: ilk, uygun: false);
}

// ------------------------------------------- dublaj, daha iyi görüntüyle

int _duzey(Kaynakli k) {
  for (final (i, e) in ['SD', '720p', '1080p', '1440p', '4K'].indexed.toList().reversed) {
    if (k.etiketler.contains(e)) return i;
  }
  return 2; // yazmıyorsa 1080p sayılır
}

/// Dublajlı kopyadan daha yüksek çözünürlüklü, telefonda rahat oynayan (4K değil) en iyi kopya.
Kaynakli? goruntuKopyasi(List<Kaynakli> l, Kaynakli ses) {
  final d = _duzey(ses);
  final havuz = l
      .where((k) => k.onbellekte && k.hash != ses.hash && !k.telefondaKasar && !k.etiketler.contains('CAM') && k.youtubeId == null && _duzey(k) > d)
      .toList()
    ..sort((a, b) => a.karsilastir(b));
  return havuz.isEmpty ? null : havuz.first;
}

/// Dublaj yalnız düşük kalitede varken: görüntü daha iyi kopyadan, Türkçe ses dublajlı kopyadan.
/// Sunucu iki sesin farkını ölçer (ilk sefer uzun sürebilir, sonra saklanır). Olmazsa null:
/// dublajlı kopya kendi görüntüsüyle oynar. iz: ses kopyasında Türkçenin kaçıncı ses olduğu.
Future<({Hazirlik hz, Kaynakli kaynak, double kayma, int iz})?> dublajaGoruntu(
    Hedef h, Kaynakli ses, String sesUrl, void Function(String) durum, Iptal iptal) async {
  if (!h.dublaj) return null;
  try {
    final g = goruntuKopyasi((await kaynaklar(h)).$1, ses);
    if (g == null || iptal.iptal) return null;
    durum('Daha iyi görüntü hazırlanıyor…');
    final hz = await izlemeyeHazirla(h, g, (_) {}, iptal, altyaziBekle: false);
    final r = await _api.post('/api/ses/birlestir', {'url': hz.url, 'ses_url': sesUrl, 'dil': ['tur', 'tr', 'tr-TR']},
        sure: const Duration(seconds: 20));
    return (hz: hz, kaynak: g, kayma: ((r as Map)['kayma'] as num).toDouble(), iz: _i(r['iz'] ?? 0));
  } catch (_) {
    return null;
  }
}

// ------------------------------------------------------ TorBox izleme akışı

const _videoUzanti = ['mkv', 'mp4', 'avi', 'm2ts', 'ts', 'webm', 'mov', 'm4v', 'wmv'];

bool videoMu(String ad) {
  final k = ad.toLowerCase();
  if (k.contains('sample') && !k.contains('samples')) return false;
  return _videoUzanti.contains(k.split('.').last);
}

/// play::pick_file ile aynı mantık: bölüm/film için en uygun dosya.
TbDosya? dosyaSec(List<TbDosya> dosyalar, Hedef h, String? ipucu) {
  final videolar = dosyalar.where((f) => videoMu(f.ad)).toList();
  final havuz = videolar.isEmpty ? List<TbDosya>.of(dosyalar) : videolar;
  if (havuz.isEmpty) return null;
  if (ipucu != null) {
    final k = ipucu.toLowerCase();
    for (final f in havuz) {
      if (f.temelAd.toLowerCase() == k) return f;
    }
  }
  if (h.bolum != null) {
    final s = h.sezon ?? 1, e = h.bolum!;
    var desenler = [
      's0*$s[ ._-]*e0*$e(\\D|\$)',
      '(\\D|^)0*${s}x0*$e(\\D|\$)',
    ];
    if (h.kitsu != null) {
      final a = h.kitsuBolum ?? e;
      desenler = [
        '(\\se|\\sep|episode|\\s-|^)[ ._]*0*$a(v\\d)?(\\D|\$)',
        '\\[0*$a(v\\d)?\\]',
        '(e|ep|episode|-|\\s)[ ._]*0*$a(v\\d)?(\\D|\$)',
        ...desenler,
      ];
    }
    for (final d in desenler) {
      final re = RegExp(d, caseSensitive: false);
      final isabet = havuz.where((f) => re.hasMatch(f.temelAd)).toList()..sort((a, b) => b.boyut.compareTo(a.boyut));
      if (isabet.isNotEmpty) return isabet.first;
    }
  }
  havuz.sort((a, b) => b.boyut.compareTo(a.boyut));
  return havuz.first;
}

class Hazirlik {
  final String url;
  final String dosyaAdi;
  final List<(String, String)> altyazilar; // (ad, srt metni)
  final List<Segment> atlamalar;

  /// Altyazı kayması bildirimi için video kimliği: "h:<moviehash>" ya da
  /// "f:<dosya adı küçük harf>" (sunucudaki _video_anahtari ile aynı).
  final String videoAnahtari;

  /// Beklenmediyse: hâlâ inen altyazılar ve video kimliği (oynatma başladıktan sonra eklenir)
  final Future<(List<(String, String)>, String)>? gecAltyazi;
  Hazirlik(this.url, this.dosyaAdi, this.altyazilar, this.atlamalar, this.videoAnahtari, {this.gecAltyazi});
}

class Iptal {
  bool iptal = false;
}

/// Hazırlanırken durum sorusu: kısa kopukluk bekleyen filmi ya da indirmeyi düşürmesin.
Future<TbTorrent> _torrentDurumu(int id, Iptal iptal) async {
  for (var kalan = 5;; kalan--) {
    try {
      return TbTorrent.oku(await _api.cekirdek('torbox/torrent', {'id': id}) as Map<String, dynamic>);
    } catch (e) {
      if (kalan == 0 || iptal.iptal || (e is ApiHata && e.kod == 401)) rethrow;
      await Future<void>.delayed(const Duration(seconds: 3));
    }
  }
}

/// Kaynak → TorBox'a ekle → hazır olmasını bekle → dosya seç → akış linki →
/// altyazılar. `durum` her adımda arayüze bilgi verir.
Future<Hazirlik> izlemeyeHazirla(Hedef h, Kaynakli k, void Function(String) durum, Iptal iptal,
    {bool altyaziBekle = true}) async {
  durum("TorBox'a ekleniyor…");
  final id = _i(await _api.cekirdek('torbox/add_magnet', {'magnet': k.magnet, 'hash': k.hash}));
  final bas = DateTime.now();
  TbTorrent t;
  while (true) {
    if (iptal.iptal) throw ApiHata('İptal edildi');
    t = await _torrentDurumu(id, iptal);
    if (t.hazir && t.dosyalar.isNotEmpty) break;
    final yuzde = t.ilerleme <= 1 ? t.ilerleme * 100 : t.ilerleme;
    durum('TorBox hazırlıyor · %${yuzde.toStringAsFixed(0)} · ${insanBoyut(t.hiz)}/s\n'
        'Önbellekte değildi, ilk kez indiriliyor');
    if (DateTime.now().difference(bas) > const Duration(hours: 1)) {
      throw ApiHata("TorBox 1 saatte hazırlayamadı; daha fazla seed'li bir kaynak dene.");
    }
    await Future.delayed(const Duration(seconds: 3));
  }
  final f = dosyaSec(t.dosyalar, h, k.dosyaAdi);
  if (f == null) throw ApiHata('Torrentte oynatılabilir dosya yok');
  durum('Akış linki alınıyor · ${f.temelAd}');
  final url = await _api.cekirdek('torbox/stream_link', {'torrent_id': id, 'file_id': f.id}) as String;

  final gelecek = altyazilar(h, url, f.temelAd);
  var alt = <(String, String)>[];
  var videoAnahtari = '';
  if (altyaziBekle) {
    durum('Altyazılar hazırlanıyor…');
    (alt, videoAnahtari) = await gelecek;
  }

  var atlama = <Segment>[];
  if (h.kitsu != null) {
    try {
      final v = await _api.cekirdek('atla/anime', {'kitsu': h.kitsu, 'episode': h.kitsuBolum ?? h.bolum ?? 1});
      atlama = (v as List).map((e) => Segment.oku(e as Map<String, dynamic>)).toList();
    } catch (_) {}
  }
  return Hazirlik(url, f.temelAd, alt, atlama, videoAnahtari, gecAltyazi: altyaziBekle ? null : gelecek);
}

int _i(dynamic v) => v is int ? v : (v as num).toInt();

/// OpenSubtitles "moviehash": boyut + ilk ve son 64 KB'ın 64 bitlik toplamı.
/// Aynı sürümün altyazısını bulmak için (kaymayı önler). İki küçük Range isteği.
Future<(String, int)?> filmHash(String url) async {
  const parca = 65536;
  try {
    final c = http.Client();
    try {
      final r1 = await c.get(Uri.parse(url), headers: {'range': 'bytes=0-${parca - 1}'}).timeout(const Duration(seconds: 15));
      final cr = r1.headers['content-range'] ?? '';
      final boyut = int.tryParse(cr.split('/').last) ?? 0;
      if (r1.statusCode != 206 || boyut < parca * 2 || r1.bodyBytes.length != parca) return null;
      final r2 = await c
          .get(Uri.parse(url), headers: {'range': 'bytes=${boyut - parca}-${boyut - 1}'}).timeout(const Duration(seconds: 15));
      if (r2.statusCode != 206 || r2.bodyBytes.length != parca) return null;
      var h = boyut;
      for (final b in [r1.bodyBytes, r2.bodyBytes]) {
        final bd = ByteData.sublistView(Uint8List.fromList(b));
        for (var i = 0; i < parca; i += 8) {
          h = h + bd.getUint64(i, Endian.little); // Dart'ta int 64 bit, taşma sarar
        }
      }
      return (h.toUnsigned(64).toRadixString(16).padLeft(16, '0'), boyut);
    } finally {
      c.close();
    }
  } catch (_) {
    return null;
  }
}

/// İndirilen altyazılar ve video kimliği.
Future<(List<(String, String)>, String)> altyazilar(Hedef h, String url, String dosyaAdi) async {
  final hash = await filmHash(url);
  final ad = dosyaAdi.toLowerCase();
  final video = hash != null ? 'h:${hash.$1}' : 'f:${ad.length > 200 ? ad.substring(0, 200) : ad}';
  try {
    final v = await _api.cekirdek(
        'altyazi/indir',
        {
          // sunucu altyazıyı videonun içindeki zamanlara oturtup verir (yapabiliyorsa)
          'url': url,
          'target': h.json,
          // yalnız Türkçe gösterilir; İngilizcesi çeviri ve zamanlama için iner
          'langs': const ['tur', 'eng'],
          'per_lang': 2,
          'hint': {'hash': hash?.$1, 'size': hash?.$2, 'filename': dosyaAdi},
        },
        sure: const Duration(seconds: 60));
    final liste = (v as List).map((e) {
      final l = e as List;
      return (l[0] as String, l[1] as String);
    }).toList();
    return (liste, video);
  } catch (_) {
    return (<(String, String)>[], video);
  }
}

/// Altyazı dosya adının parçaları. Sunucu adı "<etiket>.<dil>.<sıra>.srt"
/// ya da (kayma hafızasıyla) "<etiket>.<dil>.<sıra>.<16 hex kimlik>.srt" verir.
({String dil, int sira, String? kimlik}) altyaziParcalari(String dosya) {
  var p = dosya.split('.');
  if (p.isNotEmpty && p.last.toLowerCase() == 'srt') p = p.sublist(0, p.length - 1);
  String? kimlik;
  if (p.isNotEmpty && RegExp(r'^[0-9a-f]{16}$').hasMatch(p.last)) {
    kimlik = p.last;
    p = p.sublist(0, p.length - 1);
  }
  final sira = p.isNotEmpty ? int.tryParse(p.last) : null;
  final dil = (sira != null && p.length >= 2) ? p[p.length - 2] : '';
  return (dil: dil, sira: sira ?? 0, kimlik: kimlik);
}

String altyaziDili(String dosya) => altyaziParcalari(dosya).dil;

/// "dosya.tur.0.srt" → "Türkçe 1"
String altyaziAdi(String dosya) {
  if (dosya == yapayAltyazi) return 'Türkçe (yapay zekâ)';
  final a = altyaziParcalari(dosya);
  return '${a.dil == 'tur' ? 'Türkçe' : a.dil.toUpperCase()} ${a.sira + 1}';
}

// ------------------------------------------------------- yapay zekâ çevirisi

/// Yapay zekânın hazırladığı Türkçe altyazının adı
const yapayAltyazi = 'yapay.tur.0.srt';

class SrtSatir {
  final String zaman; // "00:00:01,000 --> 00:00:02,000"
  final double bas, son;
  final String metin;
  const SrtSatir(this.zaman, this.bas, this.son, this.metin);
}

final _srtZaman = RegExp(r'(\d+):(\d+):(\d+)[,.](\d+)\s*-->\s*(\d+):(\d+):(\d+)[,.](\d+)');

/// Metni olan satırlar, dosyadaki sırayla
List<SrtSatir> srtSatirlari(String srt) {
  final l = <SrtSatir>[];
  for (final blok in srt.replaceAll('\r', '').split(RegExp(r'\n\s*\n'))) {
    final s = blok.split('\n');
    final i = s.take(3).toList().indexWhere(_srtZaman.hasMatch);
    if (i < 0) continue;
    final metin = s.skip(i + 1).join('\n').trim();
    if (metin.isEmpty) continue;
    final m = _srtZaman.firstMatch(s[i])!;
    double sn(int g) =>
        int.parse(m[g]!) * 3600 + int.parse(m[g + 1]!) * 60 + int.parse(m[g + 2]!) + double.parse('0.${m[g + 3]}');
    l.add(SrtSatir(m[0]!, sn(1), sn(5), metin));
  }
  return l;
}

/// Çevrilmiş satırlarla altyazı dosyası. Çevrilmemiş satır yazılmaz (yabancı dilde gösterilmez).
String srtYaz(List<SrtSatir> satirlar, List<String?> metinler) {
  final b = StringBuffer();
  var n = 0;
  for (var i = 0; i < satirlar.length; i++) {
    final m = (metinler[i] ?? '').trim();
    if (m.isNotEmpty) b.write('${++n}\n${satirlar[i].zaman}\n$m\n\n');
  }
  // boş dosya oynatıcıda hata verir
  return n == 0 ? '1\n00:00:00,000 --> 00:00:00,001\n \n\n' : b.toString();
}

/// Beklemekle geçmeyecek çeviri hatası (giriş, günlük sınır, aylık bütçe)
bool _ceviriKaliciHata(Object e) => (e is ApiHata && e.kod == 401) || RegExp('giriş|sınır|bütçe').hasMatch('$e');

/// Satırları parça parça Türkçeye çevirir. Sıradaki parça hep izlenen yerden seçilir:
/// sarınca çeviri de oraya atlar. Geçici hatada (kesinti, yoğunluk) yeniden denenir.
Future<void> altyaziCevir({
  required List<SrtSatir> satirlar,
  required double Function() konum,
  required bool Function() surer,
  required void Function(List<String?> metinler, bool bitti) guncelle,
  required Future<List<String>> Function(List<String> satirlar, List<List<String>> onceki) cevir,
  Duration ara = const Duration(seconds: 1),
}) async {
  const boy = 40;
  final bekleyen = [for (var i = 0; i < satirlar.length; i += boy) i];
  final toplam = bekleyen.length;
  final metinler = List<String?>.filled(satirlar.length, null);
  var biten = 0;
  Object? hata;
  int sonu(int b) => b + boy < satirlar.length ? b + boy : satirlar.length;

  Future<void> isci() async {
    while (bekleyen.isNotEmpty && hata == null && surer()) {
      final t = konum() - 5;
      final i = bekleyen.indexWhere((b) => satirlar[sonu(b) - 1].son >= t);
      final b = bekleyen.removeAt(i < 0 ? bekleyen.length - 1 : i);
      final parca = [for (final s in satirlar.sublist(b, sonu(b))) s.metin];
      for (var d = 0;; d++) {
        try {
          // sahnenin gidişi ve hitap (sen/siz) tutsun diye önceki satırlar da verilir
          final onceki = [for (var j = b < 8 ? 0 : b - 8; j < b; j++) [satirlar[j].metin, metinler[j] ?? '']];
          final r = await cevir(parca, onceki);
          if (r.length != parca.length) throw ApiHata('Çeviri eksik geldi');
          metinler.setAll(b, r);
          break;
        } catch (e) {
          if (!surer()) return;
          if (d >= 5 || _ceviriKaliciHata(e)) {
            hata ??= e;
            return;
          }
          await Future<void>.delayed(ara * (1 << d).clamp(1, 10));
        }
      }
      if (!surer()) return;
      biten++;
      final k = konum();
      final simdi = satirlar[b].bas - 60 <= k && k <= satirlar[sonu(b) - 1].son + 5;
      if (biten == 1 || simdi || biten % 8 == 0 || biten == toplam) guncelle(metinler, biten == toplam);
    }
  }

  await Future.wait([for (var i = 0; i < 3; i++) isci()]);
  final h = hata;
  if (h != null) {
    if (biten > 0 && surer()) guncelle(metinler, true);
    throw h;
  }
}

Future<List<String>> satirlariCevir(List<String> satirlar, String baslik, [List<List<String>> onceki = const []]) async {
  final ad = baslik.length > 200 ? baslik.substring(0, 200) : baslik;
  final r = await _api.post('/api/ai/translate', {'lines': satirlar, 'title': ad, 'onceki': onceki}, sure: const Duration(minutes: 3));
  return ((r as Map)['lines'] as List).map((e) => '$e').toList();
}

/// Kullanıcı altyazıyı elle kaydırdıysa sunucuya bildirir; aynı videoyu açan
/// sonraki herkese bu kayma uygulanmış gelir. Sessizce başarısız olabilir.
Future<void> altyaziKaymasiBildir(String video, String dosya, double gecikme) async {
  final kimlik = altyaziParcalari(dosya).kimlik;
  if (kimlik == null || video.isEmpty || gecikme.abs() < 0.05) return;
  try {
    await _api.post('/api/altyazi/kayma', {'video': video, 'sub': kimlik, 'delay': gecikme});
  } catch (_) {}
}

/// İndirilen altyazıyı sunucuda videonun sesine göre eşitletir. Kayma
/// bulunduysa düzeltilmiş metni, altyazı zaten yerindeyse ya da emin
/// olunamadıysa null döner (hata da sessizce null).
Future<String?> altyaziEsitle(String url, String video, String dosya, String srt) async {
  final kimlik = altyaziParcalari(dosya).kimlik;
  if (kimlik == null || video.isEmpty) return null;
  try {
    final r = await _api.post('/api/altyazi/esitle', {
      'url': url,
      'video': video,
      'sub': kimlik,
      'srt': srt,
      'diller': ['tur', 'eng'],
    }, sure: const Duration(seconds: 150));
    return r is Map && r['srt'] is String ? r['srt'] as String : null;
  } catch (_) {
    return null;
  }
}

/// Sesten eşitleme sonucu (bir altyazı için).
class EsitlemeSonucu {
  final String ad; // altyazı dosya adı
  final String? srt; // düzeltilmiş metin (değişiklik gerekmiyorsa null)
  final bool uymuyor; // bu videoya ait değil (başka kesim/bölüm)
  final double uyum;
  EsitlemeSonucu(this.ad, this.srt, this.uymuyor, this.uyum);
}

/// Sunucu videonun sesini arka planda baştan sona dinleyip altyazıları parça
/// parça (reklam arası/kesim farklarıyla birlikte) oturtur. Bu çağrı o ana
/// kadarki en iyi sonucu döner; durum 'dinleniyor' ise birkaç saniye sonra
/// yeniden sorulur. Sunucu bu ucu bilmiyorsa (eski sürüm) null döner.
/// Dönen: (durum, sonuçlar, hazır). hazır: başlangıç yeri için düzeltme çıktı
/// (oynatma bunu bekleyerek başlar; eski sunucu bilmez → true).
Future<(String, List<EsitlemeSonucu>, bool)?> altyazilariEsitle(
    String url, String video, double baslangic, List<(String, String)> altyazilar, {double? konum}) async {
  if (video.isEmpty) return null;
  final adlar = <String, String>{};
  final liste = <Map<String, String>>[];
  for (final a in altyazilar) {
    final k = altyaziParcalari(a.$1).kimlik;
    if (k == null || adlar.containsKey(k)) continue;
    adlar[k] = a.$1;
    liste.add({'sub': k, 'srt': a.$2});
  }
  if (liste.isEmpty) return null;
  try {
    final r = await _api.post('/api/altyazi/esitle2', {
      'url': url,
      'video': video,
      'baslangic': baslangic,
      if (konum != null) 'konum': konum, // henüz dinlenmediyse sunucu burayı öne alır
      'diller': ['tur', 'eng'],
      'altyazilar': liste.take(12).toList(),
    }, sure: const Duration(seconds: 90));
    if (r is! Map) return null;
    final sonuc = <EsitlemeSonucu>[];
    for (final x in (r['sonuclar'] as List? ?? const [])) {
      final m = x as Map;
      final ad = adlar[m['sub']];
      if (ad == null) continue;
      sonuc.add(EsitlemeSonucu(ad, m['srt'] is String ? m['srt'] as String : null, m['uymuyor'] == true,
          (m['uyum'] as num?)?.toDouble() ?? 0));
    }
    return ((r['durum'] ?? 'hata') as String, sonuc, r['hazir'] != false);
  } on ApiHata catch (e) {
    if (e.kod == 404 || e.kod == 405) return ('eski', <EsitlemeSonucu>[], true);
    return null;
  } catch (_) {
    return null;
  }
}

// ----------------------------------------------------------- izleme geçmişi

Future<List<GecmisKaydi>> gecmis() async {
  final pid = _api.oturum.profil;
  if (pid == 0) return [];
  final v = await _api.get('/api/profiles/$pid/history');
  return (v as List).map((e) => GecmisKaydi.oku(e as Map<String, dynamic>)).toList();
}

/// Oynayan filmin küçük görüntüsünü sunucuya hazırlatır, hazır olunca yayının adresini döner.
/// Ses izlenen kopyadan alınır (dublaj yalnız 4K kopyada olsa da), zaman çizgisi aynıdır.
/// `surer` false dönünce beklemeyi bırakır (null).
Future<String?> goruntuHazirla({
  required String url,
  required String hash,
  required Hedef hedef,
  required int boy,
  required List<String> diller,
  required int? sesNo,
  required double konum,
  required String cihaz,
  required bool Function() surer,
}) async {
  final v = await _api.post('/api/goruntu', {
    'url': url,
    'hash': hash,
    'target': hedef.json,
    'boy': boy,
    'dil': diller.take(8).toList(),
    'ses_no': sesNo,
    'bas': konum,
    'cihaz': cihaz,
  });
  final kimlik = v is Map ? v['is'] : null;
  if (kimlik is! String) throw ApiHata('Sunucu yanıtı okunamadı');
  final bas = DateTime.now();
  while (DateTime.now().difference(bas) < const Duration(minutes: 4)) {
    if (!surer()) return null;
    final d = await _api.get('/api/goruntu/$kimlik', sure: const Duration(seconds: 40));
    if (!surer()) return null;
    if (d is! Map) break;
    if (d['durum'] == 'hazir') return Api.mutlak(d['yol'] as String);
    if (d['durum'] != 'bekle') throw ApiHata((d['neden'] ?? 'Hazırlanamadı') as String);
  }
  throw ApiHata('Hazırlanamadı');
}

Future<void> goruntuKapat(String cihaz) async {
  try {
    await _api.post('/api/goruntu/kapat', {'cihaz': cihaz});
  } catch (_) {}
}

/// Yazıldıysa true
Future<bool> gecmiseYaz(GecmisKaydi e) async {
  final pid = _api.oturum.profil;
  if (pid == 0) return false;
  e.guncellendi = DateTime.now().millisecondsSinceEpoch ~/ 1000;
  try {
    await _api.put('/api/profiles/$pid/history', {'key': e.anahtar, 'data': e.json});
    return true;
  } catch (_) {
    return false;
  }
}

Future<void> gecmistenSil(String anahtar) async {
  final pid = _api.oturum.profil;
  await _api.delete('/api/profiles/$pid/history/${Uri.encodeComponent(anahtar)}');
}

/// Resmî kanaldaki Türkçe bölümün geçmiş kaydı. Anahtarı siteyle aynıdır (resmiAnahtar):
/// katalogdaki karşılığı belliyse o bölümün, tek videolu filmde filmin, değilse videonun kendisinin.
GecmisKaydi resmiKayit(Onizleme p, ResmiVideo v, {required String? imdbId, required bool tek}) {
  final kart = v.kart;
  final anahtar = kart != null
      ? '${p.id}:${kart.$1}:${kart.$2}'
      : p.tur == Tur.movie && tek
          ? imdbId ?? p.id
          : 'yt:${v.id}';
  return GecmisKaydi(
    anahtar: anahtar,
    metaId: p.id,
    tur: p.tur.anahtar,
    stype: p.stype,
    baslik: p.ad,
    poster: p.poster,
    arkaplan: p.arkaplan,
    imdb: kart != null || anahtar == p.id ? p.id : null,
    sezon: kart?.$1 ?? v.sezon,
    bolum: kart?.$2 ?? v.bolum,
    hash: 'yt:${v.id}',
    kaynakBaslik: v.ad,
    sesDili: 'tr',
    resmi: v.id,
  );
}

// ----------------------------------------------------------------- YouTube

class YtVideo {
  final String id, baslik, kanal;
  final int sure, izlenme;
  YtVideo(this.id, this.baslik, this.kanal, this.sure, this.izlenme);
  String get kapak => 'https://i.ytimg.com/vi/$id/hqdefault.jpg';
}

Future<List<YtVideo>> youtubeAra(String q) async {
  final v = await _api.get('/api/youtube/ara?q=${Uri.encodeQueryComponent(q)}&n=15', sure: const Duration(seconds: 45));
  return ((v as Map)['entries'] as List)
      .map((e) => YtVideo(
            (e['id'] ?? '') as String,
            (e['title'] ?? '') as String,
            (e['channel'] ?? '') as String,
            (e['duration'] as num? ?? 0).toInt(),
            (e['view_count'] as num? ?? 0).toInt(),
          ))
      .toList();
}

/// Hak sahibinin Türkçe YouTube kanalındaki tam bölüm ya da film
class ResmiVideo {
  final String id, ad, kanal;
  final int? sezon, bolum;

  /// Birkaç bölüm arka arkaya
  final bool uzun;

  /// Katalogdaki karşılığı (sezon, bölüm); bulunamadıysa yok
  final (int, int)? kart;
  ResmiVideo.oku(Map<String, dynamic> j)
      : id = '${j['id']}',
        ad = '${j['ad'] ?? ''}',
        kanal = '${j['kanal'] ?? ''}',
        sezon = (j['sezon'] as num?)?.toInt(),
        bolum = (j['bolum'] as num?)?.toInt(),
        uzun = j['uzun'] == true,
        kart = switch (j['kart']) {
          [final num s, final num b] => (s.toInt(), b.toInt()),
          _ => null,
        };
  String get etiket => sezon == null || bolum == null
      ? ad
      : ad == '$bolum. bölüm'
          ? 'S$sezon B$bolum'
          : 'S$sezon B$bolum · $ad';
  String get kapak => 'https://i.ytimg.com/vi/$id/mqdefault.jpg';
}

/// Yapımın resmî kanallardaki Türkçe bölümleri; false: sunucu katalogdaki karşılıklarını hâlâ arıyor.
Future<(List<ResmiVideo>, bool)> resmiDublaj(String id, String ad, String adTr, {required bool dizi, required int yil}) async {
  final v = await _api.get(
      '/api/dublaj/resmi?id=${Uri.encodeQueryComponent(id)}&dizi=${dizi ? 1 : 0}&yil=$yil&ad=${Uri.encodeQueryComponent(ad)}&ad_tr=${Uri.encodeQueryComponent(adTr)}',
      sure: const Duration(seconds: 20));
  return (
    [for (final x in (v as Map)['videolar'] as List) ResmiVideo.oku((x as Map).cast<String, dynamic>())],
    v['eslesti'] != false,
  );
}

/// Türk yapımının (dizide o bölümün) resmî YouTube yayını; yoksa null.
Future<Kaynakli?> yerliYayin(Hedef h, Onizleme p) async {
  if (p.id.isEmpty || p.tur == Tur.anime) return null;
  final bolum = h.sezon != null && h.bolum != null ? '&sezon=${h.sezon}&bolum=${h.bolum}' : '';
  try {
    final v = await _api.get(
        '/api/youtube/yerli?id=${Uri.encodeQueryComponent(p.id)}&kind=${p.tur.anahtar}'
        '&stype=${Uri.encodeQueryComponent(p.stype)}&ad=${Uri.encodeQueryComponent(p.ad)}$bolum',
        sure: const Duration(seconds: 45));
    final x = (v as Map)['video'];
    return x is Map ? Kaynakli.youtube('${x['id']}', '${x['ad'] ?? ''}') : null;
  } catch (_) {
    return null; // öteki kaynaklardan izlenir
  }
}

/// Sunucu videoyu hazırlar; görüntü ve ses (ayrı iz) sunucudan akar.
Future<(String, String?)> youtubeHazirla(String id) async {
  final v = await _api.get('/api/youtube/hazirla/${Uri.encodeComponent(id)}', sure: const Duration(seconds: 90));
  final video = (v as Map)['video'] as String?;
  if (video == null) throw ApiHata('Sunucu akış adresi vermedi');
  final ses = v['audio'] as String?;
  return (Api.mutlak(video), ses == null ? null : Api.mutlak(ses));
}

// -------------------------------------------------------------------- spor

class Takim {
  final String ad, arma;
  final bool basketbol;
  const Takim(this.ad, this.arma, this.basketbol);
}

/// src/spor.rs TEAMS ile aynı sıra (sunucu dizinle sorar).
const takimlar = [
  Takim('Fenerbahçe', 'https://a.espncdn.com/i/teamlogos/soccer/500/436.png', false),
  Takim('Galatasaray', 'https://a.espncdn.com/i/teamlogos/soccer/500/432.png', false),
  Takim('Beşiktaş', 'https://a.espncdn.com/i/teamlogos/soccer/500/1895.png', false),
  Takim('Trabzonspor', 'https://a.espncdn.com/i/teamlogos/soccer/500/997.png', false),
  Takim('Başakşehir', 'https://a.espncdn.com/i/teamlogos/soccer/500/7914.png', false),
  Takim('Göztepe', 'https://a.espncdn.com/i/teamlogos/soccer/500/789.png', false),
  Takim('Samsunspor', 'https://a.espncdn.com/i/teamlogos/soccer/500/11429.png', false),
  Takim('Fenerbahçe Beko',
      'https://media-cdn.cortextech.io/1dU3kpCqReRp93/1BSdBWIjCiezrk/aa39750a-6203-49ee-a87d-edd0c6f0397d.png', true),
  Takim('Anadolu Efes',
      'https://media-cdn.cortextech.io/1dU3kpCqReRp93/1BSdBWIjCgOCxM/a844756c-a58d-4666-93b8-48f7337bc79d.png', true),
  Takim('Beşiktaş Basketbol',
      'https://media-cdn.cortextech.io/1dU3kpCqReRp93/1BSdBWIjHHNTU0/07707827-9461-400d-8acc-355150011194.png', true),
  Takim('Türk Telekom', 'https://media-cdn.incrowdsports.com/4ba35608-54ca-4800-a59c-f2571e6f8e13.png', true),
  Takim('Bahçeşehir Koleji', 'https://media-cdn.incrowdsports.com/1d3274d8-da86-4d21-9e97-6810ab88babe.png', true),
  Takim('Tofaş',
      'https://media-cdn.cortextech.io/1dU3kpCqReRp93/1BSdBWIjChWbHH/72e5c4e0-abe1-43ce-bfb7-dcb025bb4adc.png', true),
];

Future<List<Mac>> maclar(int idx) async {
  final v = await _api.cekirdek('spor/takim', {'idx': idx});
  return (v as List).map((e) => Mac.oku(e as Map<String, dynamic>)).toList();
}

/// Türkiye'deki resmi yayıncı ve izleme sayfası (spor::broadcaster).
(String, String?)? yayinci(String y) {
  if (y.startsWith('Süper Lig')) return ('beIN SPORTS · abonelikli', 'https://www.beinconnect.com.tr');
  if (y.startsWith('Şampiyonlar Ligi') || y.startsWith('Avrupa Ligi') || y.startsWith('Konferans Ligi')) {
    return ("TRT 1 / TRT Spor · şifresiz, tabii'de ücretsiz", 'https://www.tabii.com');
  }
  if (y.startsWith('Türkiye Kupası') || y.startsWith('Süper Kupa')) {
    return ('A Spor / ATV · şifresiz', 'https://www.aspor.com.tr/canli-yayin');
  }
  if (y.startsWith('EuroLeague') || y.startsWith('EuroCup')) {
    return ('S Sport / S Sport Plus · abonelikli', 'https://www.ssportplus.com');
  }
  return null;
}
