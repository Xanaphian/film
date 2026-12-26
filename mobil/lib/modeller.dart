// Sunucudaki serde tipleriyle aynı JSON şekilleri
// (src/catalog.rs, src/sources.rs, src/torbox.rs, src/spor.rs, src/history.rs).

String? _s(dynamic v) => v == null ? null : (v is String ? (v.isEmpty ? null : v) : v.toString());
int? _i(dynamic v) => v is int ? v : (v is num ? v.toInt() : (v is String ? int.tryParse(v) : null));
double _d(dynamic v) => v is num ? v.toDouble() : (v is String ? double.tryParse(v) ?? 0 : 0);
List<String> _l(dynamic v) => v is List ? v.whereType<String>().toList() : <String>[];

/// Rust `Kind` enum'u: "Movie" | "Series" | "Anime"
enum Tur { movie, series, anime }

extension TurX on Tur {
  String get json => switch (this) { Tur.movie => 'Movie', Tur.series => 'Series', Tur.anime => 'Anime' };
  String get anahtar => name; // geçmişteki "kind" alanı: movie/series/anime
  String get etiket => switch (this) { Tur.movie => 'Filmler', Tur.series => 'Diziler', Tur.anime => 'Anime' };
  String get tekil => switch (this) { Tur.movie => 'Film', Tur.series => 'Dizi', Tur.anime => 'Anime' };
  static Tur oku(dynamic v) {
    final s = (v ?? '').toString().toLowerCase();
    return s == 'series' ? Tur.series : (s == 'anime' ? Tur.anime : Tur.movie);
  }
}

/// Rust `Src` enum'u. Birim varyantlar düz metin, diğerleri tek anahtarlı nesne.
class Kaynak {
  final Object json;
  const Kaynak._(this.json);
  static const top = Kaynak._('Top');
  static const trend = Kaynak._('Trending');

  /// Resmî kanallardan Türkçe dublajıyla izlenebilenler (server/dublaj.py)
  static const dublaj = Kaynak._('Dublaj');
  static const dublajAsya = Kaynak._('DublajAsya');
  static Kaynak tur(String g) => Kaynak._({'Genre': g});
  static Kaynak dil(String d) => Kaynak._({'Lang': d});
  static Kaynak ara(String q) => Kaynak._({'Search': q});
  @override
  String toString() => json.toString();
}

class Onizleme {
  final String id;
  final Tur tur;
  final String stype;
  final String ad;
  final String? poster, yil, arkaplan, puan, aciklama;
  final List<String> turler;

  Onizleme({
    required this.id,
    required this.tur,
    required this.stype,
    required this.ad,
    this.poster,
    this.yil,
    this.arkaplan,
    this.puan,
    this.aciklama,
    this.turler = const [],
  });

  factory Onizleme.oku(Map<String, dynamic> j) => Onizleme(
        id: j['id'] as String,
        tur: TurX.oku(j['kind']),
        stype: (j['stype'] ?? 'movie') as String,
        ad: (j['name'] ?? '') as String,
        poster: _s(j['poster']),
        yil: _s(j['year']),
        arkaplan: _s(j['background']),
        puan: _s(j['rating']),
        aciklama: _s(j['description']),
        turler: _l(j['genres']),
      );

  Map<String, dynamic> get json => {
        'id': id,
        'kind': tur.json,
        'stype': stype,
        'name': ad,
        'poster': poster,
        'year': yil,
        'background': arkaplan,
        'rating': puan,
        'description': aciklama,
        'genres': turler,
      };
}

/// "Neyi izliyoruz?" — kaynak ve altyazı aramasının hedefi.
/// TMDB'nin iki harfli dil kodu → dosyalardaki ses izi kodları
List<String> sesKodlari(String kod) => [
      kod,
      ...const {
            'tr': ['tur'],
            'en': ['eng'],
            'de': ['ger', 'deu'],
            'fr': ['fre', 'fra'],
            'es': ['spa'],
            'it': ['ita'],
            'ja': ['jpn'],
            'ko': ['kor'],
            'ru': ['rus'],
            'zh': ['chi', 'zho', 'yue', 'cmn'],
            'cn': ['zh', 'chi', 'zho', 'yue', 'cmn'],
            'pt': ['por'],
            'hi': ['hin'],
            'ar': ['ara'],
            'fa': ['per', 'fas'],
            'da': ['dan'],
            'sv': ['swe'],
            'no': ['nor', 'nob'],
            'nl': ['dut', 'nld'],
            'pl': ['pol'],
            'uk': ['ukr'],
            'th': ['tha'],
            'he': ['heb'],
            'el': ['gre', 'ell'],
            'fi': ['fin'],
            'is': ['ice', 'isl'],
            'hu': ['hun'],
            'cs': ['cze', 'ces'],
            'ro': ['rum', 'ron'],
            'bg': ['bul'],
            'sr': ['srp'],
            'hr': ['hrv'],
            'id': ['ind'],
            'vi': ['vie'],
            'ta': ['tam'],
            'te': ['tel'],
            'ml': ['mal'],
            'bn': ['ben'],
            'ur': ['urd'],
            'ka': ['geo', 'kat'],
            'et': ['est'],
          }[kod] ??
          const <String>[],
    ];

/// Videodaki ses izlerinden beklenen dilde olan var mı? Etiketsiz iz ya da
/// tanımadığımız dil varsa bilinemez: true.
bool sesVar(String dil, Iterable<String> izler) {
  final k = sesKodlari(dil);
  if (k.length < 2 || izler.isEmpty) return true;
  return izler.any((i) {
    final l = i.toLowerCase();
    return l.isEmpty || l == 'und' || l == 'mul' || k.contains(l) || k.contains(l.split('-').first);
  });
}

class Hedef {
  String baslik;
  String? imdb;
  int? sezon, bolum;
  String? kitsu;
  int? kitsuBolum;
  bool turkce;

  /// Beklenen ses dili (ISO 639-1): 'tr' Türkçe dublaj, başka kod yapımın kendi dili (altyazılı)
  String? sesDili;
  bool get dublaj => !turkce && sesDili == 'tr';

  Hedef({required this.baslik, this.imdb, this.sezon, this.bolum, this.kitsu, this.kitsuBolum, this.turkce = false, this.sesDili});

  factory Hedef.oku(Map<String, dynamic> j) {
    final k = j['kitsu'];
    return Hedef(
      baslik: (j['title'] ?? '') as String,
      imdb: _s(j['imdb']),
      sezon: _i(j['season']),
      bolum: _i(j['episode']),
      kitsu: k is List && k.length == 2 ? k[0].toString() : null,
      kitsuBolum: k is List && k.length == 2 ? _i(k[1]) : null,
      turkce: j['turkish'] == true,
    );
  }

  Map<String, dynamic> get json => {
        'title': baslik,
        'imdb': imdb,
        'season': sezon,
        'episode': bolum,
        'kitsu': kitsu == null ? null : [kitsu, kitsuBolum ?? 1],
        'turkish': turkce,
      };

  /// Masaüstündeki `target_key` ile aynı: geçmiş kaydının anahtarı.
  String get anahtar {
    if (kitsu != null) return 'kitsu:$kitsu:${kitsuBolum ?? 1}';
    if (imdb != null && sezon != null && bolum != null) return '$imdb:$sezon:$bolum';
    if (imdb != null) return imdb!;
    return baslik;
  }

  String get etiket => (sezon != null && bolum != null)
      ? '$baslik · S${sezon.toString().padLeft(2, '0')}E${bolum.toString().padLeft(2, '0')}'
      : baslik;
}

class Bolum {
  final int sezon, no;
  final String baslik;
  final String? kucukResim, ozet;
  final Hedef hedef;
  Bolum(this.sezon, this.no, this.baslik, this.kucukResim, this.ozet, this.hedef);
  factory Bolum.oku(Map<String, dynamic> j) => Bolum(
        _i(j['season']) ?? 1,
        _i(j['episode']) ?? 0,
        (j['title'] ?? '') as String,
        _s(j['thumbnail']),
        _s(j['overview']),
        Hedef.oku((j['target'] ?? {}) as Map<String, dynamic>),
      );
}

class Oyuncu {
  final int? tmdbId;
  final String ad, karakter;
  final String? foto;
  Oyuncu(this.tmdbId, this.ad, this.karakter, this.foto);
  factory Oyuncu.oku(Map<String, dynamic> j) =>
      Oyuncu(_i(j['tmdb_id']), (j['name'] ?? '') as String, (j['character'] ?? '') as String, _s(j['photo']));
}

class Detay {
  final Onizleme onizleme;
  final String? logo, puan, sure, imdbId, fragman, ulke;
  final String aciklama;
  final List<String> turler;
  final List<Bolum> bolumler;
  final List<Oyuncu> oyuncular;
  final int? tmdbId;

  Detay({
    required this.onizleme,
    this.logo,
    this.puan,
    this.sure,
    this.imdbId,
    this.fragman,
    this.ulke,
    required this.aciklama,
    required this.turler,
    required this.bolumler,
    required this.oyuncular,
    this.tmdbId,
  });

  factory Detay.oku(Map<String, dynamic> j) => Detay(
        onizleme: Onizleme.oku(j['preview'] as Map<String, dynamic>),
        logo: _s(j['logo']),
        puan: _s(j['rating']),
        sure: _s(j['runtime']),
        imdbId: _s(j['imdb_id']),
        fragman: _s(j['trailer']),
        ulke: _s(j['country']),
        aciklama: (j['description'] ?? '') as String,
        turler: _l(j['genres']),
        bolumler: ((j['episodes'] ?? []) as List).map((e) => Bolum.oku(e as Map<String, dynamic>)).toList(),
        oyuncular: ((j['cast'] ?? []) as List).map((e) => Oyuncu.oku(e as Map<String, dynamic>)).toList(),
        tmdbId: _i(j['tmdb_id']),
      );

  bool get turkUlke {
    final c = (ulke ?? '').toLowerCase();
    return c.contains('turkey') || c.contains('türkiye') || c.contains('turkiye');
  }

  /// Film için kaynak hedefi (catalog::movie_target).
  Hedef get filmHedefi => Hedef(
        baslik: onizleme.ad,
        imdb: imdbId,
        kitsu: onizleme.tur == Tur.anime ? onizleme.id.replaceFirst('kitsu:', '') : null,
        kitsuBolum: onizleme.tur == Tur.anime ? 1 : null,
        turkce: turkUlke,
      );
}

/// TMDB ek bilgileri (tmdb::Extras)
class Ekler {
  final String? orijinalAd, ozetTr, fragman;
  final String orijinalDil;
  final double? oy;
  final List<Oyuncu> oyuncular;

  /// Türkiye'deki adı ve abonelikle izlenebildiği platformlar (TMDB/JustWatch)
  final String? adTr;
  final List<String> nerede;
  Ekler(this.orijinalAd, this.orijinalDil, this.ozetTr, this.oy, this.oyuncular, this.fragman,
      {this.adTr, this.nerede = const []});
  factory Ekler.oku(Map<String, dynamic> j) => Ekler(
        _s(j['original_title']),
        (j['original_language'] ?? '') as String,
        _s(j['overview_tr']),
        j['vote'] is num ? (j['vote'] as num).toDouble() : null,
        ((j['cast'] ?? []) as List).map((e) => Oyuncu.oku(e as Map<String, dynamic>)).toList(),
        _s(j['trailer']),
        adTr: _s(j['ad_tr']),
        nerede: [for (final x in (j['nerede'] ?? []) as List) '$x'],
      );
}

/// sources::Source
class Kaynakli {
  final String hash, baslik, koken;
  final int? boyut, seed;
  final bool onbellekte;
  final String? dosyaAdi;
  final int puan;
  final List<String> etiketler;
  final bool? sesTr;

  /// Addan okunan ses dilleri (ISO 639-1); '*' birden çok ses, boş: bilinmiyor
  final List<String> sesler;

  Kaynakli({
    required this.hash,
    required this.baslik,
    this.boyut,
    this.seed,
    required this.onbellekte,
    required this.koken,
    this.dosyaAdi,
    this.puan = 0,
    this.etiketler = const [],
    this.sesTr,
    this.sesler = const [],
  });

  factory Kaynakli.oku(Map<String, dynamic> j) => Kaynakli(
        hash: (j['hash'] ?? '') as String,
        baslik: (j['title'] ?? '') as String,
        boyut: _i(j['size']),
        seed: _i(j['seeders']),
        onbellekte: j['cached'] == true,
        koken: (j['origin'] ?? '') as String,
        dosyaAdi: _s(j['filename']),
        puan: _i(j['score']) ?? 0,
        etiketler: _l(j['tags']),
        sesTr: j['audio_tr'] is bool ? j['audio_tr'] as bool : null,
        sesler: _l(j['sesler']),
      );

  /// Resmî YouTube yayını: kaynak özeti yerine 'yt:<video kimliği>' tutulur
  factory Kaynakli.youtube(String id, String baslik) =>
      Kaynakli(hash: 'yt:$id', baslik: baslik, onbellekte: true, koken: 'YouTube', sesTr: true);
  String? get youtubeId => hash.startsWith('yt:') ? hash.substring(3) : null;

  String get magnet => 'magnet:?xt=urn:btih:$hash&dn=${Uri.encodeQueryComponent(baslik)}';

  /// Yabancı yapımın Türkçe dublajlı kopyası (sinema çekimi sayılmaz)
  bool get dublajli => sesTr == true && !etiketler.contains('CAM');

  /// Yapımın kendi sesi bulunması beklenir mi? Yalnız başka dile dublajlı görünen
  /// kopya (Alman dizisinin Rusçası) uygun değildir.
  bool orijinalOlabilir(String? dil) {
    if (dil == null || sesler.isEmpty) return true;
    return sesler.contains(dil == 'cn' ? 'zh' : dil) || sesler.contains('*');
  }

  static final _telefonaAgir = RegExp(r'true[ ._-]?hd|remux', caseSensitive: false);

  /// Telefondaki oynatıcının çözemediği ses (Dolby TrueHD; remux'larda olur)
  bool get telefondaSorunlu => _telefonaAgir.hasMatch('$baslik ${dosyaAdi ?? ''}');

  /// 4K / Dolby Vision: telefon ve tabletlerde takılır ya da renkleri bozuk
  /// çıkar (çok yüksek bit hızı, 10 bit HEVC). Otomatik seçimde sona kalır.
  static final _cokAgir = RegExp(r'2160p|\b4k\b|\buhd\b|dolby.?vision|\bdv\b|\bdovi\b', caseSensitive: false);
  bool get telefondaKasar => _cokAgir.hasMatch('$baslik ${dosyaAdi ?? ''}');

  /// sources::rank — (önbellekte, telefonda oynar, puan, boyut, seed)
  int karsilastir(Kaynakli b) {
    if (onbellekte != b.onbellekte) return onbellekte ? -1 : 1;
    if (telefondaSorunlu != b.telefondaSorunlu) return telefondaSorunlu ? 1 : -1;
    if (telefondaKasar != b.telefondaKasar) return telefondaKasar ? 1 : -1;
    if (puan != b.puan) return b.puan.compareTo(puan);
    if ((boyut ?? 0) != (b.boyut ?? 0)) return (b.boyut ?? 0).compareTo(boyut ?? 0);
    return (b.seed ?? 0).compareTo(seed ?? 0);
  }
}

class TbDosya {
  final int id;
  final String ad, kisaAd;
  final int boyut;
  TbDosya(this.id, this.ad, this.kisaAd, this.boyut);
  factory TbDosya.oku(Map<String, dynamic> j) =>
      TbDosya(_i(j['id']) ?? 0, (j['name'] ?? '') as String, (j['short_name'] ?? '') as String, _i(j['size']) ?? 0);
  String get temelAd {
    final n = kisaAd.isEmpty ? ad : kisaAd;
    return n.split('/').last;
  }
}

class TbTorrent {
  final int id;
  final double ilerleme;
  final bool bitti, mevcut;
  final int hiz;
  final String durum;
  final List<TbDosya> dosyalar;
  TbTorrent(this.id, this.ilerleme, this.bitti, this.mevcut, this.hiz, this.durum, this.dosyalar);
  factory TbTorrent.oku(Map<String, dynamic> j) => TbTorrent(
        _i(j['id']) ?? 0,
        _d(j['progress']),
        j['download_finished'] == true,
        j['download_present'] == true,
        _i(j['download_speed']) ?? 0,
        (j['download_state'] ?? '') as String,
        ((j['files'] ?? []) as List).map((e) => TbDosya.oku(e as Map<String, dynamic>)).toList(),
      );
  bool get hazir => mevcut || bitti;
}

/// history::Entry — "Kaldığın yerden devam et"
class GecmisKaydi {
  String anahtar, metaId, tur, stype, baslik;
  String? poster, arkaplan, imdb;
  int? sezon, bolum;
  String? kitsu;
  int? kitsuBolum;
  String hash, kaynakBaslik;
  String? dosyaAdi;

  /// Seçilen ses dili; devam ederken aynı ses açılsın ([Hedef.sesDili])
  String? sesDili;

  /// Resmî kanaldaki Türkçe bölümse YouTube kimliği (site ve televizyonla aynı alan)
  String? resmi;
  double konum, sure;
  int guncellendi;

  GecmisKaydi({
    required this.anahtar,
    required this.metaId,
    required this.tur,
    required this.stype,
    required this.baslik,
    this.poster,
    this.arkaplan,
    this.imdb,
    this.sezon,
    this.bolum,
    this.kitsu,
    this.kitsuBolum,
    required this.hash,
    required this.kaynakBaslik,
    this.dosyaAdi,
    this.sesDili,
    this.resmi,
    this.konum = 0,
    this.sure = 0,
    this.guncellendi = 0,
  });

  factory GecmisKaydi.oku(Map<String, dynamic> j) {
    final k = j['kitsu'];
    return GecmisKaydi(
      anahtar: (j['key'] ?? '') as String,
      metaId: (j['meta_id'] ?? '') as String,
      tur: (j['kind'] ?? 'movie') as String,
      stype: (j['stype'] ?? 'movie') as String,
      baslik: (j['title'] ?? '') as String,
      poster: _s(j['poster']),
      arkaplan: _s(j['background']),
      imdb: _s(j['imdb']),
      sezon: _i(j['season']),
      bolum: _i(j['episode']),
      kitsu: k is List && k.length == 2 ? k[0].toString() : null,
      kitsuBolum: k is List && k.length == 2 ? _i(k[1]) : null,
      hash: (j['hash'] ?? '') as String,
      kaynakBaslik: (j['source_title'] ?? '') as String,
      dosyaAdi: _s(j['filename']),
      sesDili: _s(j['ses_dili']),
      resmi: _s(j['resmi']),
      konum: _d(j['position']),
      sure: _d(j['duration']),
      guncellendi: _i(j['updated']) ?? 0,
    );
  }

  Map<String, dynamic> get json => {
        'key': anahtar,
        'meta_id': metaId,
        'kind': tur,
        'stype': stype,
        'title': baslik,
        'poster': poster,
        'background': arkaplan,
        'imdb': imdb,
        'season': sezon,
        'episode': bolum,
        'kitsu': kitsu == null ? null : [kitsu, kitsuBolum ?? 1],
        'hash': hash,
        'source_title': kaynakBaslik,
        'filename': dosyaAdi,
        if (sesDili != null) 'ses_dili': sesDili,
        if (resmi != null) 'resmi': resmi,
        'position': konum,
        'duration': sure,
        'updated': guncellendi,
      };

  double get ilerleme => sure > 0 ? (konum / sure).clamp(0.0, 1.0) : 0;
  bool get bitti => sure > 0 && (sure - konum < 180 || ilerleme > 0.94);

  String get kalanEtiket {
    final kalan = ((sure - konum).clamp(0, double.infinity) / 60).round();
    final b = (sezon != null && bolum != null) ? 'S$sezon · B$bolum · ' : '';
    if (sure <= 0) return '${b}Devam et';
    if (kalan >= 60) return '$b${kalan ~/ 60} sa ${kalan % 60} dk kaldı';
    return '$b$kalan dk kaldı';
  }

  Hedef get hedef =>
      Hedef(baslik: baslik, imdb: imdb, sezon: sezon, bolum: bolum, kitsu: kitsu, kitsuBolum: kitsuBolum, sesDili: sesDili);

  Kaynakli get kaynak => Kaynakli(hash: hash, baslik: kaynakBaslik, onbellekte: true, koken: '', dosyaAdi: dosyaAdi);

  Onizleme get onizleme => Onizleme(
        id: metaId,
        tur: TurX.oku(tur),
        stype: stype,
        ad: baslik,
        poster: poster,
        arkaplan: arkaplan,
      );
}

class Profil {
  final int id;
  final String ad;
  final String? avatar;
  final int renk;
  final bool cocuk;
  Profil(this.id, this.ad, this.avatar, this.renk, this.cocuk);
  factory Profil.oku(Map<String, dynamic> j) =>
      Profil(_i(j['id']) ?? 0, (j['name'] ?? '') as String, _s(j['avatar']), _i(j['color']) ?? 0, j['is_kid'] == true);
}

// --------------------------------------------------------------- spor

class Taraf {
  final String ad;
  final String? arma, skor;
  final bool kazandi;
  Taraf(this.ad, this.arma, this.skor, this.kazandi);
  factory Taraf.oku(Map<String, dynamic> j) =>
      Taraf((j['name'] ?? '') as String, _s(j['crest']), _s(j['score']), j['winner'] == true);
}

class Mac {
  final String id, yarisma, durum, detay;
  final int baslangic;
  final Taraf ev, dep;
  final String? yer;
  Mac(this.id, this.baslangic, this.yarisma, this.ev, this.dep, this.durum, this.detay, this.yer);
  factory Mac.oku(Map<String, dynamic> j) => Mac(
        (j['id'] ?? '').toString(),
        _i(j['start']) ?? 0,
        (j['competition'] ?? '') as String,
        Taraf.oku(j['home'] as Map<String, dynamic>),
        Taraf.oku(j['away'] as Map<String, dynamic>),
        (j['state'] ?? 'Pre') as String,
        (j['detail'] ?? '') as String,
        _s(j['venue']),
      );
  bool get canli => durum == 'Live';
  bool get bitti => durum == 'Post';
}

class Segment {
  final String tur;
  final double bas, son;
  Segment(this.tur, this.bas, this.son);
  factory Segment.oku(Map<String, dynamic> j) => Segment((j['kind'] ?? '') as String, _d(j['start']), _d(j['end']));
}

String insanBoyut(int? b) {
  if (b == null || b <= 0) return '';
  const birim = ['B', 'KB', 'MB', 'GB', 'TB'];
  var x = b.toDouble();
  var i = 0;
  while (x >= 1024 && i < birim.length - 1) {
    x /= 1024;
    i++;
  }
  return '${x.toStringAsFixed(i >= 3 ? 1 : 0)} ${birim[i]}';
}

/// Altyazıdaki son konuşmanın bittiği an (sn). Çeviri/reklam satırları sayılmaz.
/// Jeneriğin (sondaki isimlerin) başladığı yeri tahmin etmekte kullanılır.
double? sonKonusma(String srt) {
  final reklam = RegExp(
      r'sync|subtit|altyaz|çeviri|ceviri|www\.|http|\.com|\.org|\.net|opensub|addic7ed|translat|download|corrected|ripped|encoded',
      caseSensitive: false);
  final zaman = RegExp(r'-->\s*(\d+):(\d+):(\d+)[,.](\d+)');
  double? son;
  for (final blok in srt.replaceAll('\r\n', '\n').split('\n\n')) {
    final m = zaman.firstMatch(blok);
    if (m == null) continue;
    final yazi = blok.substring(m.end).split('\n').skip(1).join(' ').trim();
    if (yazi.isEmpty || reklam.hasMatch(yazi)) continue;
    final t = int.parse(m.group(1)!) * 3600 +
        int.parse(m.group(2)!) * 60 +
        int.parse(m.group(3)!) +
        double.parse('0.${m.group(4)!}');
    if (son == null || t > son) son = t;
  }
  return son;
}

/// Jeneriğin başladığı an: anime / bölüm adlarından gelen "ed" aralığı, yoksa
/// altyazıdaki son konuşmadan biraz sonrası (en erken 4 dk kala), o da yoksa sondan 20 sn.
double? jenerikBasi(double sure, List<Segment> atlamalar, double? sonKonusma) {
  if (sure < 300) return null;
  for (final g in atlamalar) {
    if (g.tur == 'ed' && g.bas > sure * 0.5) return g.bas;
  }
  final t = sonKonusma != null && sonKonusma > 0
      ? (sonKonusma + 3 > sure - 240 ? sonKonusma + 3 : sure - 240)
      : sure - 20;
  return t < sure - 8 ? t : sure - 8;
}
