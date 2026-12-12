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
/// dublaj seçiliyse dublajlılar önce.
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
      if (h.dublaj && a.dublajli != b.dublajli) return a.dublajli ? -1 : 1;
      return a.karsilastir(b);
    });
  }
  return (liste, uyarilar);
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
    t = TbTorrent.oku(await _api.cekirdek('torbox/torrent', {'id': id}) as Map<String, dynamic>);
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
  final diller = [..._api.oturum.altyaziDilleri];
  try {
    final v = await _api.cekirdek(
        'altyazi/indir',
        {
          'target': h.json,
          'langs': diller,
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
  final a = altyaziParcalari(dosya);
  final ad = const {
        'tur': 'Türkçe',
        'eng': 'İngilizce',
        'ger': 'Almanca',
        'fre': 'Fransızca',
        'spa': 'İspanyolca',
        'ara': 'Arapça',
        'rus': 'Rusça',
      }[a.dil] ??
      a.dil.toUpperCase();
  return '$ad ${a.sira + 1}';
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

Future<void> gecmiseYaz(GecmisKaydi e) async {
  final pid = _api.oturum.profil;
  if (pid == 0) return;
  e.guncellendi = DateTime.now().millisecondsSinceEpoch ~/ 1000;
  try {
    await _api.put('/api/profiles/$pid/history', {'key': e.anahtar, 'data': e.json});
  } catch (_) {}
}

Future<void> gecmistenSil(String anahtar) async {
  final pid = _api.oturum.profil;
  await _api.delete('/api/profiles/$pid/history/${Uri.encodeComponent(anahtar)}');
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
