// Watch Naphian sunucusuyla konuşan katman. Uygulamada hiçbir API anahtarı
// yoktur: TorBox, TMDB, kaynak, altyazı ve spor işleri sunucu çekirdeğinde
// (`/api/cekirdek/<yol>`) yapılır; burada yalnızca oturum jetonu tutulur.

import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:shared_preferences/shared_preferences.dart';

const String sunucu = String.fromEnvironment('SUNUCU', defaultValue: 'https://film.xanaphian.com');

class ApiHata implements Exception {
  final String mesaj;
  final int kod;
  ApiHata(this.mesaj, [this.kod = 0]);
  @override
  String toString() => mesaj;
}

/// Oturum: erişim şifresi geçildi mi, jeton, kullanıcı adı, seçili profil.
class Oturum {
  bool erisimTamam = false;
  String erisimSifresi = '';
  String jeton = '';
  String kullanici = '';
  int profil = 0;
  List<String> altyaziDilleri = ['tur', 'eng'];

  /// Altyazı boyutu çarpanı (0.5–2.5) ve alttan yüksekliği (ekranın %'si, 0–45)
  double altyaziBoyut = 1.0;
  int altyaziKonum = 0;

  static const _k = 'oturum';

  static Future<Oturum> yukle() async {
    final p = await SharedPreferences.getInstance();
    final o = Oturum();
    final s = p.getString(_k);
    if (s != null) {
      try {
        final j = jsonDecode(s) as Map<String, dynamic>;
        o.erisimTamam = j['erisim'] == true;
        o.erisimSifresi = (j['erisim_sifresi'] ?? '') as String;
        o.jeton = (j['jeton'] ?? '') as String;
        o.kullanici = (j['kullanici'] ?? '') as String;
        o.profil = (j['profil'] ?? 0) as int;
        final d = j['diller'];
        if (d is List && d.isNotEmpty) o.altyaziDilleri = d.cast<String>();
        final b = j['altyazi_boyut'];
        if (b is num) o.altyaziBoyut = b.toDouble().clamp(0.5, 2.5);
        final k = j['altyazi_konum'];
        if (k is num) o.altyaziKonum = k.toInt().clamp(0, 45);
      } catch (_) {}
    }
    return o;
  }

  Future<void> kaydet() async {
    final p = await SharedPreferences.getInstance();
    await p.setString(
        _k,
        jsonEncode({
          'erisim': erisimTamam,
          'erisim_sifresi': erisimSifresi,
          'jeton': jeton,
          'kullanici': kullanici,
          'profil': profil,
          'diller': altyaziDilleri,
          'altyazi_boyut': altyaziBoyut,
          'altyazi_konum': altyaziKonum,
        }));
  }
}

class Api {
  Api._();
  static final Api i = Api._();

  final http.Client _c = http.Client();
  Oturum oturum = Oturum();

  /// Oturum düşünce (401) arayüz giriş ekranına döner.
  final StreamController<void> oturumDustu = StreamController.broadcast();

  static String mutlak(String yol) => yol.startsWith('http') ? yol : '$sunucu$yol';

  Map<String, String> get basliklar => _basliklar;

  Map<String, String> get _basliklar => {
        'content-type': 'application/json',
        'user-agent': 'WatchNaphian-Android/0.1',
        if (oturum.jeton.isNotEmpty) 'authorization': 'Bearer ${oturum.jeton}',
      };

  Future<dynamic> _gonder(Future<http.Response> Function() f, {bool sessiz401 = false}) async {
    http.Response r;
    try {
      r = await f();
    } on TimeoutException {
      throw ApiHata('Sunucu yanıt vermedi, bağlantını kontrol et');
    } catch (e) {
      throw ApiHata('Sunucuya bağlanılamadı. İnternet bağlantını kontrol et.');
    }
    dynamic v;
    try {
      v = r.body.isEmpty ? null : jsonDecode(utf8.decode(r.bodyBytes));
    } catch (_) {
      v = null;
    }
    if (r.statusCode >= 200 && r.statusCode < 300) return v;
    var mesaj = (v is Map && (v['error'] ?? v['detail']) is String) ? (v['error'] ?? v['detail']) as String : '';
    if (mesaj.isEmpty) {
      mesaj = switch (r.statusCode) {
        429 => 'Çok fazla istek, biraz sonra tekrar dene',
        502 || 503 || 504 => 'Sunucu şu an meşgul, birazdan tekrar dene',
        _ => 'Sunucu hatası (${r.statusCode})',
      };
    }
    if (r.statusCode == 401 && !sessiz401) {
      oturum.jeton = '';
      await oturum.kaydet();
      oturumDustu.add(null);
    }
    throw ApiHata(mesaj, r.statusCode);
  }

  Future<dynamic> get(String yol, {Duration sure = const Duration(seconds: 30)}) =>
      _gonder(() => _c.get(Uri.parse(mutlak(yol)), headers: _basliklar).timeout(sure));

  Future<dynamic> post(String yol, Object? govde, {Duration sure = const Duration(seconds: 30), bool sessiz401 = false}) =>
      _gonder(() => _c.post(Uri.parse(mutlak(yol)), headers: _basliklar, body: jsonEncode(govde ?? {})).timeout(sure),
          sessiz401: sessiz401);

  Future<dynamic> put(String yol, Object? govde) =>
      _gonder(() => _c.put(Uri.parse(mutlak(yol)), headers: _basliklar, body: jsonEncode(govde ?? {})).timeout(const Duration(seconds: 20)));

  Future<dynamic> delete(String yol) =>
      _gonder(() => _c.delete(Uri.parse(mutlak(yol)), headers: _basliklar).timeout(const Duration(seconds: 20)));

  /// Sunucu çekirdeği: `{"sonuc": ...}` ya da `{"error": ...}` döner.
  Future<dynamic> cekirdek(String yol, Map<String, dynamic> girdi, {Duration sure = const Duration(seconds: 60)}) async {
    final v = await post('/api/cekirdek/$yol', girdi, sure: sure);
    if (v is Map && v.containsKey('sonuc')) return v['sonuc'];
    if (v is Map && v['error'] is String) throw ApiHata(v['error'] as String);
    throw ApiHata('Sunucu yanıtı okunamadı ($yol)');
  }

  // ------------------------------------------------------------ hesap

  Future<void> erisimKontrol(String sifre) async {
    await post('/api/access', {'access_password': sifre}, sessiz401: true);
    oturum.erisimTamam = true;
    oturum.erisimSifresi = sifre;
    await oturum.kaydet();
  }

  Future<void> girisYap(String kullanici, String sifre) async {
    final v = await post('/api/login', {'username': kullanici, 'password': sifre}, sessiz401: true);
    await _jetonKaydet(v);
  }

  Future<void> kayitOl(String kullanici, String sifre) async {
    final v = await post('/api/register',
        {'username': kullanici, 'password': sifre, 'access_password': oturum.erisimSifresi},
        sessiz401: true);
    await _jetonKaydet(v);
  }

  Future<void> _jetonKaydet(dynamic v) async {
    if (v is! Map || v['token'] is! String) throw ApiHata('Sunucu oturum vermedi');
    oturum.jeton = v['token'] as String;
    oturum.kullanici = (v['username'] ?? '') as String;
    oturum.profil = 0;
    await oturum.kaydet();
  }

  Future<void> cikisYap() async {
    try {
      await post('/api/logout', {}, sessiz401: true);
    } catch (_) {}
    oturum.jeton = '';
    oturum.profil = 0;
    await oturum.kaydet();
  }
}
