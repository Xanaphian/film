// Çevrimdışı indirmeler. Sunucu videoyu telefon için küçültür (720p ya da 480p
// H.264, stereo ses) ve doğrudan akıtır; telefon dosyayı ve altyazıları
// uygulamanın kendi klasörüne yazar. İzlenen bölüm istenirse kendiliğinden silinir.
//
// İndirmeler sırayla (tek tek) yapılır. Uygulama kapanırsa yarım kalan indirme
// bir sonraki açılışta baştan başlar.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:http/http.dart' as http;
import 'package:path_provider/path_provider.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'api.dart';
import 'modeller.dart';
import 'servis.dart';

enum IndirmeDurumu { sirada, hazirlaniyor, iniyor, tamam, hata }

/// Kalite: '720' (Standart) ya da '480' (Daha az yer).
const kaliteAdlari = {'720': 'Standart (720p)', '480': 'Daha az yer (480p)'};

/// Bir dakikalık videonun ortalama boyutu (MB). Ölçüm: 720p'de sahneye göre
/// saatte ~170–350 MB; tahmin üst tarafa yakın tutulur.
const _dakikaBasiMb = {'720': 4.5, '480': 2.6};

/// Yaklaşık indirme boyutu (bayt).
int tahminiBoyut(int dakika, String kalite) => (dakika * (_dakikaBasiMb[kalite] ?? 4.5) * 1024 * 1024).round();

/// "53 min", "1h 30min", "2 sa 5 dk" gibi süre yazısından dakika.
int? sureDakika(String? s) {
  if (s == null) return null;
  final sa = RegExp(r'(\d+)\s*(h|sa)').firstMatch(s);
  final dk = RegExp(r'(\d+)\s*(min|m\b|dk)').firstMatch(s);
  final t = (sa != null ? int.parse(sa.group(1)!) * 60 : 0) + (dk != null ? int.parse(dk.group(1)!) : 0);
  if (t > 0) return t;
  final yalin = int.tryParse(s.trim());
  return yalin;
}

class IndirilenAltyazi {
  final String ad; // sunucunun verdiği dosya adı (dil ve kimlik içerir)
  final String yol;
  IndirilenAltyazi(this.ad, this.yol);
  Map<String, dynamic> get json => {'ad': ad, 'yol': yol};
  factory IndirilenAltyazi.oku(Map<String, dynamic> j) => IndirilenAltyazi(j['ad'] as String, j['yol'] as String);
}

class Indirme {
  final String id; // hedef anahtarı (ör. tt0944947:1:2)
  final GecmisKaydi kayit; // başlık, afiş, sezon/bölüm, kaldığı yer
  final String bolumAdi;
  final bool turkce;
  String kalite;
  IndirmeDurumu durum;
  double yuzde; // 0..1
  int boyut; // bayt (inerken o ana kadarki)
  String? hata;
  String? dosya;
  List<IndirilenAltyazi> altyazilar;
  List<Segment> atlamalar;
  final int eklendi;

  Indirme({
    required this.id,
    required this.kayit,
    this.bolumAdi = '',
    this.turkce = false,
    this.kalite = '720',
    this.durum = IndirmeDurumu.sirada,
    this.yuzde = 0,
    this.boyut = 0,
    this.hata,
    this.dosya,
    List<IndirilenAltyazi>? altyazilar,
    List<Segment>? atlamalar,
    int? eklendi,
  })  : altyazilar = altyazilar ?? [],
        atlamalar = atlamalar ?? [],
        eklendi = eklendi ?? DateTime.now().millisecondsSinceEpoch;

  Hedef get hedef => kayit.hedef..turkce = turkce;
  bool get dizi => kayit.sezon != null && kayit.bolum != null;
  bool get bitti => durum == IndirmeDurumu.tamam;
  bool get suruyor => durum == IndirmeDurumu.hazirlaniyor || durum == IndirmeDurumu.iniyor;

  String get baslik => dizi ? 'S${kayit.sezon} · B${kayit.bolum}${bolumAdi.isNotEmpty ? '  $bolumAdi' : ''}' : kayit.baslik;

  Map<String, dynamic> get json => {
        'id': id,
        'kayit': kayit.json,
        'bolum_adi': bolumAdi,
        'turkce': turkce,
        'kalite': kalite,
        'durum': durum.name,
        'boyut': boyut,
        'hata': hata,
        'dosya': dosya,
        'altyazilar': altyazilar.map((a) => a.json).toList(),
        'atlamalar': atlamalar.map((g) => {'kind': g.tur, 'start': g.bas, 'end': g.son}).toList(),
        'eklendi': eklendi,
      };

  factory Indirme.oku(Map<String, dynamic> j) => Indirme(
        id: j['id'] as String,
        kayit: GecmisKaydi.oku(j['kayit'] as Map<String, dynamic>),
        bolumAdi: (j['bolum_adi'] ?? '') as String,
        turkce: j['turkce'] == true,
        kalite: (j['kalite'] ?? '720') as String,
        durum: IndirmeDurumu.values.firstWhere((d) => d.name == j['durum'], orElse: () => IndirmeDurumu.sirada),
        boyut: (j['boyut'] as num?)?.toInt() ?? 0,
        hata: j['hata'] as String?,
        dosya: j['dosya'] as String?,
        altyazilar: ((j['altyazilar'] ?? []) as List).map((e) => IndirilenAltyazi.oku(e as Map<String, dynamic>)).toList(),
        atlamalar: ((j['atlamalar'] ?? []) as List).map((e) => Segment.oku(e as Map<String, dynamic>)).toList(),
        eklendi: (j['eklendi'] as num?)?.toInt(),
      );
}

/// Telefonda ağır olan kaynaklar (4K, HDR, remux) indirmede seçilmez: sunucuda
/// küçültmesi çok uzun sürer, HDR renkleri de soluk çıkar.
final _indirmeyeAgir = RegExp(r'2160p|\b4k\b|uhd|hdr|dolby.?vision|\bdv\b|remux', caseSensitive: false);

class Indirmeler extends ChangeNotifier {
  Indirmeler._();
  static final Indirmeler i = Indirmeler._();

  final List<Indirme> liste = [];
  Directory? _klasor;
  bool _calisiyor = false;
  Indirme? _simdiki;
  http.Client? _istemci;
  bool _iptal = false;

  /// Ayarlar
  String kalite = '720';
  bool izleninceSil = true;

  Future<void> yukle() async {
    try {
      final p = await SharedPreferences.getInstance();
      kalite = p.getString('indir_kalite') ?? '720';
      izleninceSil = p.getBool('indir_izlenince_sil') ?? true;
      final k = Directory('${(await getApplicationDocumentsDirectory()).path}/indirilenler');
      await k.create(recursive: true);
      _klasor = k;
      final f = File('${k.path}/liste.json');
      if (await f.exists()) {
        final j = jsonDecode(await f.readAsString()) as List;
        liste
          ..clear()
          ..addAll(j.map((e) => Indirme.oku(e as Map<String, dynamic>)));
      }
      for (final d in liste) {
        // iPhone uygulamanın klasörünü her güncellemede taşır: kayıtlı tam yol eskir, dosya adı kalır
        if (Platform.isIOS) {
          String burada(String yol) => '${k.path}/${yol.split('/').last}';
          if (d.dosya != null) d.dosya = burada(d.dosya!);
          d.altyazilar = [for (final a in d.altyazilar) IndirilenAltyazi(a.ad, burada(a.yol))];
        }
        // dosyası silinmişse ya da yarıda kalmışsa
        if (d.bitti && (d.dosya == null || !File(d.dosya!).existsSync())) {
          d.durum = IndirmeDurumu.hata;
          d.hata = 'Dosya bulunamadı';
        }
        if (d.suruyor) d.durum = IndirmeDurumu.sirada;
      }
      notifyListeners();
      _isle();
    } catch (e) {
      debugPrint('indirmeler: $e');
    }
  }

  Future<void> ayarla({String? kalite, bool? izleninceSil}) async {
    final p = await SharedPreferences.getInstance();
    if (kalite != null) {
      this.kalite = kalite;
      await p.setString('indir_kalite', kalite);
    }
    if (izleninceSil != null) {
      this.izleninceSil = izleninceSil;
      await p.setBool('indir_izlenince_sil', izleninceSil);
    }
    notifyListeners();
  }

  Indirme? bul(String id) {
    for (final d in liste) {
      if (d.id == id) return d;
    }
    return null;
  }

  /// Bu dizinin (meta) indirilmiş bölümleri, sıralı
  List<Indirme> dizininBolumleri(String metaId) => liste.where((d) => d.kayit.metaId == metaId && d.dizi).toList()
    ..sort((a, b) => a.kayit.sezon != b.kayit.sezon
        ? a.kayit.sezon!.compareTo(b.kayit.sezon!)
        : a.kayit.bolum!.compareTo(b.kayit.bolum!));

  /// Telefonda kapladığı toplam yer (bayt)
  int get toplamBoyut => liste.fold(0, (t, d) => t + d.boyut);

  Future<void> _yazma = Future.value();

  /// Yazmalar sıraya girer ve dosya bütün olarak yer değiştirir: iki kayıt üst üste binince ya da
  /// uygulama o an kapanınca liste bozulup bütün indirmeler kaybolmasın.
  Future<void> _kaydet() => _yazma = _yazma.then((_) async {
        final k = _klasor;
        if (k == null) return;
        try {
          final yeni = File('${k.path}/liste.json.yeni');
          await yeni.writeAsString(jsonEncode(liste.map((d) => d.json).toList()), flush: true);
          await yeni.rename('${k.path}/liste.json');
        } catch (e) {
          debugPrint('indirme listesi: $e');
        }
      });

  /// İndirme sırasına ekler. Zaten varsa (hata verdiyse) yeniden dener.
  void ekle(Hedef h, Onizleme p, {String bolumAdi = '', String? kalite}) {
    final var_ = bul(h.anahtar);
    if (var_ != null) {
      if (var_.durum == IndirmeDurumu.hata) tekrarDene(var_);
      return;
    }
    final kayit = GecmisKaydi(
      anahtar: h.anahtar,
      metaId: p.id,
      tur: p.tur.anahtar,
      stype: p.stype,
      baslik: h.baslik,
      poster: p.poster,
      arkaplan: p.arkaplan,
      imdb: h.imdb,
      sezon: h.sezon,
      bolum: h.bolum,
      kitsu: h.kitsu,
      kitsuBolum: h.kitsuBolum,
      hash: '',
      kaynakBaslik: '',
      sesDili: h.sesDili,
    );
    liste.add(Indirme(id: h.anahtar, kayit: kayit, bolumAdi: bolumAdi, turkce: h.turkce, kalite: kalite ?? this.kalite));
    notifyListeners();
    _kaydet();
    _isle();
  }

  void tekrarDene(Indirme d) {
    d
      ..durum = IndirmeDurumu.sirada
      ..hata = null
      ..yuzde = 0;
    notifyListeners();
    _isle();
  }

  /// İndirmeyi siler (sürüyorsa durdurur), dosyaları kaldırır.
  Future<void> sil(String id) async {
    final d = bul(id);
    if (d == null) return;
    if (identical(d, _simdiki)) {
      _iptal = true;
      _istemci?.close();
    }
    liste.remove(d);
    notifyListeners();
    await _dosyalariSil(d);
    await _kaydet();
  }

  Future<void> _dosyalariSil(Indirme d) async {
    for (final yol in [if (d.dosya != null) d.dosya!, ...d.altyazilar.map((a) => a.yol)]) {
      try {
        await File(yol).delete();
      } catch (_) {}
    }
    try {
      await File('${_klasor?.path}/${_dosyaAdi(d.id)}.mkv.part').delete();
    } catch (_) {}
  }

  /// Oynatıcıdan: kaldığı yer (çevrimdışıyken sunucuya yazılamaz)
  void konumKaydet(String id, double konum, double sure) {
    final d = bul(id);
    if (d == null) return;
    d.kayit
      ..konum = konum
      ..sure = sure;
    _kaydet();
  }

  /// Oynatıcı kapanırken: bölüm bittiyse ve ayar açıksa indirilen dosya silinir.
  void izlendiyseSil(String id) {
    final d = bul(id);
    if (d != null && izleninceSil && d.bitti && d.kayit.bitti) sil(id);
  }

  String _dosyaAdi(String id) => id.replaceAll(RegExp(r'[^A-Za-z0-9_-]'), '_');

  Future<void> _isle() async {
    if (_calisiyor || _klasor == null) return;
    _calisiyor = true;
    try {
      while (true) {
        final sira = liste.where((d) => d.durum == IndirmeDurumu.sirada).toList();
        if (sira.isEmpty) break;
        final d = sira.first;
        _simdiki = d;
        _iptal = false;
        try {
          await _indir(d);
        } catch (e) {
          if (liste.contains(d) && !_iptal) {
            d.durum = IndirmeDurumu.hata;
            d.hata = e is ApiHata ? e.mesaj : 'Bağlantı kesildi';
          }
          try {
            await File('${_klasor!.path}/${_dosyaAdi(d.id)}.mkv.part').delete();
          } catch (_) {}
        }
        _simdiki = null;
        notifyListeners();
        await _kaydet();
      }
    } finally {
      _calisiyor = false;
    }
  }

  void _guncelle(Indirme d, {IndirmeDurumu? durum, String? hata}) {
    if (durum != null) d.durum = durum;
    d.hata = hata;
    notifyListeners();
  }

  Future<void> _indir(Indirme d) async {
    final iptal = Iptal();
    void denetle() {
      if (_iptal || !liste.contains(d)) {
        iptal.iptal = true;
        throw ApiHata('İptal edildi');
      }
    }

    _guncelle(d, durum: IndirmeDurumu.hazirlaniyor, hata: 'Kaynak aranıyor…');
    final h = d.hedef;
    await sesDiliniBelirle(h);
    final (kaynakListesi, _) = await kaynaklar(h);
    denetle();
    if (kaynakListesi.isEmpty) throw ApiHata('Kaynak bulunamadı');
    final dublajlilar = h.dublaj ? kaynakListesi.where((k) => k.dublajli).toList() : const <Kaynakli>[];
    final adaylar = dublajlilar.isNotEmpty ? dublajlilar : kaynakListesi;
    final hafif = adaylar.where((k) => !_indirmeyeAgir.hasMatch(k.baslik)).toList();
    final (:hz, kaynak: k, uygun: _) =
        await uygunKopyaHazirla(h, (hafif.isNotEmpty ? hafif : adaylar).first, (m) => _guncelle(d, hata: m), iptal);
    denetle();
    d.kayit
      ..hash = k.hash
      ..kaynakBaslik = k.baslik
      ..dosyaAdi = hz.dosyaAdi;
    d.atlamalar = hz.atlamalar;
    // altyazıların sese göre eşitlenmesi sunucuda şimdiden başlasın (bitince sonucu alınır)
    if (hz.altyazilar.isNotEmpty && !d.turkce) {
      unawaited(altyazilariEsitle(hz.url, hz.videoAnahtari, 0, hz.altyazilar).catchError((_) => null));
    }

    final ad = _dosyaAdi(d.id);
    final parca = File('${_klasor!.path}/$ad.mkv.part');
    while (true) {
      denetle();
      final istemci = http.Client();
      _istemci = istemci;
      try {
        final r = http.Request('POST', Uri.parse('$sunucu/api/indir/akis'))
          ..headers.addAll(Api.i.basliklar)
          ..body = jsonEncode({
            'url': hz.url,
            'kalite': d.kalite,
            'diller': d.turkce || h.dublaj ? sesKodlari('tr') : [if (h.sesDili != null) ...sesKodlari(h.sesDili!)],
          });
        final yanit = await istemci.send(r).timeout(const Duration(seconds: 90));
        if (yanit.statusCode == 429) {
          // sunucu başka indirmeleri sıkıştırıyor: biraz sonra yeniden
          await yanit.stream.drain<void>();
          _guncelle(d, durum: IndirmeDurumu.sirada, hata: 'Sunucu meşgul, sırada bekliyor…');
          await Future.delayed(const Duration(seconds: 20));
          continue;
        }
        if (yanit.statusCode != 200) {
          final metin = await yanit.stream.bytesToString();
          String m = 'İndirilemedi (${yanit.statusCode})';
          try {
            m = (jsonDecode(metin) as Map)['error'] as String;
          } catch (_) {}
          throw ApiHata(m);
        }
        final isId = yanit.headers['x-is'] ?? '';
        _guncelle(d, durum: IndirmeDurumu.iniyor, hata: null);
        d.boyut = 0;
        d.yuzde = 0;
        final cikis = parca.openWrite();
        var sonBildirim = DateTime.now();
        var sonSoru = DateTime.now();
        try {
          // bağlantı sessizce ölürse sıradaki indirmeler sonsuza dek beklemesin
          await for (final p in yanit.stream.timeout(const Duration(minutes: 3))) {
            cikis.add(p);
            d.boyut += p.length;
            final simdi = DateTime.now();
            if (isId.isNotEmpty && simdi.difference(sonSoru) > const Duration(seconds: 4)) {
              sonSoru = simdi;
              unawaited(_ilerleme(d, isId));
            }
            if (simdi.difference(sonBildirim) > const Duration(milliseconds: 700)) {
              sonBildirim = simdi;
              notifyListeners();
            }
          }
        } finally {
          await cikis.close();
        }
        denetle();
        // akış bitti: sıkıştırma gerçekten tamamlandı mı?
        if (isId.isNotEmpty) {
          final durum = await Api.i.get('/api/indir/durum/$isId');
          if (durum is Map && durum['basarili'] != true) throw ApiHata('Sıkıştırma yarıda kaldı, tekrar dene');
        }
        break;
      } finally {
        istemci.close();
        _istemci = null;
      }
    }

    final hedefDosya = File('${_klasor!.path}/$ad.mkv');
    if (await hedefDosya.exists()) await hedefDosya.delete();
    await parca.rename(hedefDosya.path);
    d.dosya = hedefDosya.path;
    d.boyut = await hedefDosya.length();
    d.yuzde = 1;

    // altyazılar: sunucunun o ana kadar sesten bulduğu düzeltmeyle kaydedilir
    final metinler = {for (final a in hz.altyazilar) a.$1: a.$2};
    if (hz.altyazilar.isNotEmpty && !d.turkce) {
      try {
        final r = await altyazilariEsitle(hz.url, hz.videoAnahtari, 0, hz.altyazilar);
        for (final s in r?.$2 ?? const <EsitlemeSonucu>[]) {
          if (s.uymuyor) {
            metinler.remove(s.ad);
          } else if (s.srt != null && metinler.containsKey(s.ad)) {
            metinler[s.ad] = s.srt!;
          }
        }
      } catch (_) {}
    }
    // yalnız Türkçe saklanır; yoksa İngilizcesi çevrilir. Çeviri olmazsa İngilizcesi
    // kalır (gösterilmez), izlerken yeniden denenir.
    final yabanci = [for (final a in metinler.keys) if (altyaziDili(a) != 'tur') a];
    if (yabanci.length == metinler.length && yabanci.isNotEmpty && !d.turkce && !h.dublaj) {
      final satirlar = srtSatirlari(metinler[yabanci.first]!);
      _guncelle(d, hata: 'Türkçe altyazı hazırlanıyor…');
      try {
        await altyaziCevir(
          satirlar: satirlar,
          konum: () => 0,
          surer: () => !_iptal && liste.contains(d),
          cevir: (l, o) => satirlariCevir(l, h.baslik, o),
          guncelle: (m, bitti) {
            if (bitti && !m.contains(null)) metinler[yapayAltyazi] = srtYaz(satirlar, m);
          },
        );
      } catch (_) {}
      denetle();
      if (metinler.containsKey(yapayAltyazi)) yabanci.forEach(metinler.remove);
    } else {
      yabanci.forEach(metinler.remove);
    }
    denetle(); // bu arada silindiyse geride altyazı dosyası kalmasın
    final alt = <IndirilenAltyazi>[];
    var n = 0;
    for (final e in metinler.entries) {
      final f = File('${_klasor!.path}/$ad.${n++}.srt');
      await f.writeAsString(e.value);
      alt.add(IndirilenAltyazi(e.key, f.path));
    }
    d.altyazilar = alt;
    _guncelle(d, durum: IndirmeDurumu.tamam, hata: null);
  }

  Future<void> _ilerleme(Indirme d, String isId) async {
    try {
      final v = await Api.i.get('/api/indir/durum/$isId', sure: const Duration(seconds: 10));
      if (v is Map && v['yuzde'] is num) d.yuzde = (v['yuzde'] as num).toDouble().clamp(0.0, 1.0);
    } catch (_) {}
  }
}
