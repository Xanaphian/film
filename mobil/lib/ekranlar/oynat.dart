// Kaynak listesi, izlemeye hazırlık (TorBox) ve media_kit (libmpv) oynatıcı.
// MKV, HEVC, DTS, AC3 oynatılır; harici altyazı ve ayrı ses izi eklenir.

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:media_kit/media_kit.dart';
import 'package:media_kit_video/media_kit_video.dart';
import 'package:url_launcher/url_launcher.dart';

import 'dart:io';

import '../api.dart';
import '../indirmeler.dart';
import '../modeller.dart';
import '../ortak.dart';
import '../servis.dart';
import '../tema.dart';

// ------------------------------------------------------------ kaynak seçimi

/// Kaynak listesini açar; seçilen kaynakla izlemeyi başlatır.
Future<void> kaynakSec(BuildContext context, Hedef h, Onizleme p) async {
  final secilen = await showModalBottomSheet<Kaynakli>(
    context: context,
    useRootNavigator: true,
    isScrollControlled: true,
    constraints: const BoxConstraints(maxWidth: 760),
    shape: const RoundedRectangleBorder(borderRadius: BorderRadius.vertical(top: Radius.circular(18))),
    builder: (_) => _KaynakListesi(h),
  );
  if (secilen == null || !context.mounted) return;
  await izle(context, h, secilen, p);
}

/// Tek dokunuşla izle: kaynaklar bulunur, en iyisi (önbellekte, telefonda
/// çalan, en yüksek puanlı) kendiliğinden açılır. Kaynak yoksa liste gösterilir.
/// `onceki`: ses değiştirilip başka kopyayla devam ediliyorsa kaldığı yer.
Future<void> hizliIzle(BuildContext context, Hedef h, Onizleme p, {GecmisKaydi? onceki}) async {
  final iptal = Iptal();
  final secilen = await showDialog<Kaynakli?>(
    context: context,
    useRootNavigator: true,
    barrierDismissible: false,
    builder: (c) => _EnIyiKaynak(h, p, iptal),
  );
  if (!context.mounted || iptal.iptal) return;
  if (secilen == null) {
    await kaynakSec(context, h, p);
  } else {
    await izle(context, h, secilen, p, onceki: onceki);
  }
}

class _EnIyiKaynak extends StatefulWidget {
  final Hedef h;
  final Onizleme p;
  final Iptal iptal;
  const _EnIyiKaynak(this.h, this.p, this.iptal);
  @override
  State<_EnIyiKaynak> createState() => _EnIyiKaynakState();
}

class _EnIyiKaynakState extends State<_EnIyiKaynak> {
  @override
  void initState() {
    super.initState();
    _bul();
  }

  Future<void> _bul() async {
    Kaynakli? k;
    try {
      // Türk yapımında önce resmî YouTube yayını
      if (widget.h.turkce) k = await yerliYayin(widget.h, widget.p);
      if (k == null && !widget.iptal.iptal) k = (await kaynaklar(widget.h)).$1.firstOrNull;
    } catch (_) {}
    if (mounted && !widget.iptal.iptal) Navigator.pop(context, k);
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
        content: Row(children: [
          const SizedBox(width: 22, height: 22, child: CircularProgressIndicator(strokeWidth: 2.5)),
          const SizedBox(width: 18),
          Expanded(child: Text('${widget.h.etiket}\nEn iyi kaynak bulunuyor…', style: const TextStyle(height: 1.4))),
        ]),
        actions: [
          TextButton(
            onPressed: () {
              widget.iptal.iptal = true;
              Navigator.pop(context, null);
            },
            child: const Text('Vazgeç', style: TextStyle(color: R.soluk)),
          ),
        ],
      );
}

class _KaynakListesi extends StatefulWidget {
  final Hedef h;
  const _KaynakListesi(this.h);
  @override
  State<_KaynakListesi> createState() => _KaynakListesiState();
}

class _KaynakListesiState extends State<_KaynakListesi> {
  List<Kaynakli>? _liste;
  List<String> _uyarilar = [];
  String? _hata;

  @override
  void initState() {
    super.initState();
    _yukle();
  }

  Future<void> _yukle() async {
    setState(() {
      _hata = null;
      _liste = null;
    });
    try {
      final (l, u) = await kaynaklar(widget.h);
      if (mounted) {
        setState(() {
          _liste = l;
          _uyarilar = u;
        });
      }
    } catch (e) {
      if (mounted) setState(() => _hata = e.toString());
    }
  }

  @override
  Widget build(BuildContext context) {
    return DraggableScrollableSheet(
      expand: false,
      initialChildSize: 0.75,
      minChildSize: 0.4,
      maxChildSize: 0.95,
      builder: (_, kaydir) {
        final l = _liste;
        return Column(children: [
          const SizedBox(height: 10),
          Container(width: 40, height: 4, decoration: BoxDecoration(color: R.silik, borderRadius: BorderRadius.circular(2))),
          ListTile(
            title: Text(widget.h.etiket, style: const TextStyle(fontWeight: FontWeight.w700)),
            subtitle: Text(l == null ? 'Kaynaklar aranıyor…' : '${l.length} kaynak'),
            trailing: l != null && l.isNotEmpty
                ? FilledButton(onPressed: () => Navigator.pop(context, l.first), child: const Text('En iyisini oynat'))
                : null,
          ),
          for (final u in _uyarilar)
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 2),
              child: Text(u, style: const TextStyle(color: R.silik, fontSize: 12)),
            ),
          const Divider(height: 16),
          Expanded(
            child: _hata != null
                ? HataGorunumu(_hata!, tekrar: _yukle)
                : l == null
                    ? const Yukleniyor(metin: 'TorBox ve Torrentio taranıyor…')
                    : l.isEmpty
                        ? const HataGorunumu('Bu içerik için kaynak bulunamadı')
                        : ListView.builder(
                            controller: kaydir,
                            itemCount: l.length,
                            itemBuilder: (_, i) => _satir(l[i]),
                          ),
          ),
        ]);
      },
    );
  }

  Widget _rozet(String yazi, {Color bg = R.yuzey3, Color fg = R.metin}) => Container(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
        decoration: BoxDecoration(color: bg, borderRadius: BorderRadius.circular(6)),
        child: Text(yazi, style: TextStyle(fontSize: 11.5, color: fg, fontWeight: FontWeight.w600)),
      );

  Widget _satir(Kaynakli k) {
    return InkWell(
      onTap: () => Navigator.pop(context, k),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text(k.baslik, maxLines: 2, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 13.5)),
          const SizedBox(height: 6),
          Wrap(spacing: 6, runSpacing: 4, children: [
            if (k.onbellekte) _rozet('Anında açılır', bg: R.hazirBg, fg: R.hazirFg),
            if (k.telefondaSorunlu) _rozet('Sesi telefonda çalmayabilir', bg: const Color(0xFF3A1E1E), fg: R.tehlike),
            if (k.telefondaKasar) _rozet('Telefonda takılabilir', bg: const Color(0xFF3A1E1E), fg: R.tehlike),
            if (k.sesTr == true) _rozet('Türkçe ses', bg: const Color(0xFF1E3A2A), fg: const Color(0xFFA8E6BE)),
            for (final t in k.etiketler) _rozet(t),
            if (k.boyut != null) _rozet(insanBoyut(k.boyut), bg: R.yuzey2, fg: R.soluk),
            if (k.seed != null) _rozet('👤 ${k.seed}', bg: R.yuzey2, fg: R.soluk),
            if (k.koken.isNotEmpty) _rozet(k.koken, bg: R.yuzey2, fg: R.silik),
          ]),
        ]),
      ),
    );
  }
}

// ------------------------------------------------------------------ izle

/// Kaynağı hazırlar ve oynatıcıyı açar. Geçmiş kaydı kaldığı yeri tutar.
Future<void> izle(BuildContext context, Hedef h, Kaynakli k, Onizleme? p, {GecmisKaydi? onceki}) async {
  final kayit = GecmisKaydi(
    anahtar: h.anahtar,
    metaId: p?.id ?? onceki?.metaId ?? '',
    tur: p?.tur.anahtar ?? onceki?.tur ?? 'movie',
    stype: p?.stype ?? onceki?.stype ?? 'movie',
    baslik: h.baslik,
    poster: p?.poster ?? onceki?.poster,
    arkaplan: p?.arkaplan ?? onceki?.arkaplan,
    imdb: h.imdb,
    sezon: h.sezon,
    bolum: h.bolum,
    kitsu: h.kitsu,
    kitsuBolum: h.kitsuBolum,
    hash: k.hash,
    kaynakBaslik: k.baslik,
    dosyaAdi: k.dosyaAdi,
    sesDili: h.sesDili,
    konum: onceki?.konum ?? 0,
    sure: onceki?.sure ?? 0,
  );
  final bas = (onceki != null && !onceki.bitti && onceki.konum > 5) ? onceki.konum : null;
  await Navigator.of(context, rootNavigator: true).push(MaterialPageRoute(
    builder: (_) => _HazirlaSayfasi(hedef: h, kaynak: k, kayit: kayit, bas: bas),
  ));
}

Future<void> kaldigiYerdenIzle(BuildContext context, GecmisKaydi e) async {
  // ekran açık beklerken başka cihazda izlenmiş olabilir: kaydın son hâli
  try {
    final l = await gecmis().timeout(const Duration(seconds: 3));
    e = l.firstWhere((x) => x.anahtar == e.anahtar, orElse: () => e);
  } catch (_) {}
  if (!context.mounted) return;
  if (e.resmi != null) {
    final bolum = e.sezon != null && e.bolum != null ? ' · S${e.sezon} B${e.bolum}' : '';
    return youtubeOynat(context, e.resmi!, '${e.baslik}$bolum', kayit: e);
  }
  await izle(context, e.hedef, e.kaynak, null, onceki: e);
}

/// İndirilmiş filmi/bölümü internetsiz oynatır (altyazılar telefondan).
Future<void> indirileniOynat(BuildContext context, Indirme d) async {
  final dosya = d.dosya;
  if (dosya == null || !File(dosya).existsSync()) {
    bildir(context, 'Dosya bulunamadı, yeniden indir', hata: true);
    return;
  }
  final alt = <(String, String)>[];
  for (final a in d.altyazilar) {
    try {
      alt.add((a.ad, await File(a.yol).readAsString()));
    } catch (_) {}
  }
  final k = d.kayit;
  final bas = (!k.bitti && k.konum > 5) ? k.konum : null;
  if (!context.mounted) return;
  await Navigator.of(context, rootNavigator: true).push(MaterialPageRoute(
    builder: (_) => OynaticiSayfasi(
      url: dosya,
      baslik: d.hedef.etiket,
      altyazilar: alt,
      atlamalar: d.atlamalar,
      turkce: d.turkce,
      kayit: k,
      bas: bas,
      indirme: d.id,
    ),
  ));
}

/// `kayit` verilirse (resmî Türkçe bölüm) kaldığı yer tutulur ve oradan başlar.
Future<void> youtubeOynat(BuildContext context, String id, String baslik, {GecmisKaydi? kayit}) async {
  final bas = kayit != null && !kayit.bitti && kayit.konum > 5 ? kayit.konum : null;
  await Navigator.of(context, rootNavigator: true).push(MaterialPageRoute(
    builder: (_) => _HazirlaSayfasi.youtube(youtubeId: id, baslik: baslik, kayit: kayit, bas: bas),
  ));
}

class _HazirlaSayfasi extends StatefulWidget {
  final Hedef? hedef;
  final Kaynakli? kaynak;
  final GecmisKaydi? kayit;
  final double? bas;
  final String? youtubeId;
  final String baslik;

  _HazirlaSayfasi({required Hedef this.hedef, required Kaynakli this.kaynak, required this.kayit, this.bas})
      : youtubeId = null,
        baslik = hedef.etiket;

  const _HazirlaSayfasi.youtube({required String this.youtubeId, required this.baslik, this.kayit, this.bas})
      : hedef = null,
        kaynak = null;

  @override
  State<_HazirlaSayfasi> createState() => _HazirlaSayfasiState();
}

class _HazirlaSayfasiState extends State<_HazirlaSayfasi> {
  String _durum = 'Hazırlanıyor…';
  String? _hata;
  final _iptal = Iptal();

  @override
  void initState() {
    super.initState();
    _basla();
  }

  @override
  void dispose() {
    _iptal.iptal = true;
    super.dispose();
  }

  Future<void> _basla() async {
    setState(() {
      _hata = null;
      _durum = 'Hazırlanıyor…';
    });
    try {
      final Widget oynatici;
      if (widget.youtubeId != null) {
        setState(() => _durum = 'YouTube hazırlanıyor…');
        final (video, ses) = await youtubeHazirla(widget.youtubeId!);
        oynatici = OynaticiSayfasi(url: video, sesUrl: ses, baslik: widget.baslik, turkce: widget.kayit != null, kayit: widget.kayit, bas: widget.bas);
      } else {
        final h = widget.hedef!;
        var ilk = widget.kaynak!;
        final yt = ilk.youtubeId;
        if (yt != null) {
          h.turkce = true;
          setState(() => _durum = 'YouTube hazırlanıyor…');
          (String, String?)? akis;
          try {
            akis = await youtubeHazirla(yt);
          } catch (_) {
            // açılamadı: öteki kaynakların en iyisi
            final l = (await kaynaklar(h)).$1;
            if (l.isEmpty) {
              unawaited(launchUrl(Uri.parse('https://www.youtube.com/watch?v=$yt'), mode: LaunchMode.externalApplication));
              throw ApiHata("Uygulamada açılamadı, YouTube'da açılıyor");
            }
            ilk = l.first;
          }
          if (!mounted || _iptal.iptal) return;
          if (akis != null) {
            _ac(OynaticiSayfasi(
                url: akis.$1, sesUrl: akis.$2, baslik: widget.baslik, turkce: true, kayit: widget.kayit, bas: widget.bas));
            return;
          }
        }
        final (:hz, :kaynak, :uygun) = await uygunKopyaHazirla(h, ilk, (d) {
          if (mounted) setState(() => _durum = d);
        }, _iptal, altyaziBekle: false);
        widget.kayit!
          ..sesDili = h.sesDili
          ..hash = kaynak.hash
          ..kaynakBaslik = kaynak.baslik
          ..dosyaAdi = hz.dosyaAdi;
        if (!uygun && !h.dublaj && mounted) bildir(context, 'Yapımın kendi dilinde kopya bulunamadı');
        final iyi = uygun
            ? await dublajaGoruntu(h, kaynak, hz.url, (d) {
                if (mounted) setState(() => _durum = d);
              }, _iptal)
                // ilk ölçüm uzun sürer: film bekletilmez, sunucu ölçer, sonraki açılışta hazır olur
                .timeout(const Duration(seconds: 5), onTimeout: () => null)
            : null;
        if (!mounted || _iptal.iptal) return;
        oynatici = iyi != null
            ? OynaticiSayfasi(
                url: iyi.hz.url,
                sesUrl: hz.url,
                sesKayma: iyi.kayma,
                sesIz: iyi.iz,
                gecAltyazi: iyi.hz.gecAltyazi,
                baslik: widget.baslik,
                atlamalar: hz.atlamalar,
                kayit: widget.kayit,
                bas: widget.bas,
              )
            : OynaticiSayfasi(
          url: hz.url,
          baslik: widget.baslik,
          gecAltyazi: hz.gecAltyazi,
          atlamalar: hz.atlamalar,
          turkce: widget.hedef!.turkce,
          kayit: widget.kayit,
          bas: widget.bas,
          hedef: widget.hedef,
        );
      }
      if (!mounted || _iptal.iptal) return;
      _ac(oynatici);
    } catch (e) {
      if (mounted && !_iptal.iptal) setState(() => _hata = e.toString());
    }
  }

  void _ac(Widget oynatici) => Navigator.of(context).pushReplacement(PageRouteBuilder(
        pageBuilder: (_, __, ___) => oynatici,
        transitionDuration: Duration.zero,
      ));

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      backgroundColor: Colors.black,
      appBar: AppBar(backgroundColor: Colors.black, title: Text(widget.baslik, style: const TextStyle(fontSize: 16))),
      body: Center(
        child: Padding(
          padding: const EdgeInsets.all(28),
          child: _hata != null
              ? Column(mainAxisSize: MainAxisSize.min, children: [
                  const Icon(Icons.error_outline, color: R.tehlike, size: 40),
                  const SizedBox(height: 12),
                  Text(_hata!, textAlign: TextAlign.center, style: const TextStyle(color: R.soluk)),
                  const SizedBox(height: 18),
                  Wrap(spacing: 10, children: [
                    OutlinedButton(onPressed: _basla, child: const Text('Tekrar dene')),
                    FilledButton(onPressed: () => Navigator.pop(context), child: const Text('Geri dön')),
                  ]),
                ])
              : Column(mainAxisSize: MainAxisSize.min, children: [
                  const SizedBox(width: 34, height: 34, child: CircularProgressIndicator(strokeWidth: 3)),
                  const SizedBox(height: 20),
                  Text(_durum, textAlign: TextAlign.center, style: const TextStyle(color: R.soluk, height: 1.4)),
                  const SizedBox(height: 22),
                  TextButton(onPressed: () => Navigator.pop(context), child: const Text('Vazgeç')),
                ]),
        ),
      ),
    );
  }
}

// --------------------------------------------------------------- oynatıcı

class OynaticiSayfasi extends StatefulWidget {
  final String url;
  final String? sesUrl;

  /// Ayrı ses başka kopyadansa: görüntüdeki saniye = sesteki saniye + kayma
  final double sesKayma;

  /// Ayrı ses dosyasındaki kaçıncı ses çalacak (iki dilli dosyada ilki çoğu kez İngilizcedir)
  final int sesIz;
  final String baslik;
  final List<(String, String)> altyazilar;

  /// Oynatma başlarken hâlâ inen altyazılar ve video kimliği
  final Future<(List<(String, String)>, String)>? gecAltyazi;
  final List<Segment> atlamalar;
  final bool turkce;
  final GecmisKaydi? kayit;
  final double? bas;
  final String videoAnahtari;
  /// İndirilmiş dosya oynatılıyorsa indirmenin kimliği (internet gerekmez)
  final String? indirme;

  /// Depodan izleniyorsa ne izlendiği: verilirse çözünürlük seçilebilir
  final Hedef? hedef;

  const OynaticiSayfasi({
    super.key,
    required this.url,
    required this.baslik,
    this.sesUrl,
    this.sesKayma = 0,
    this.sesIz = 0,
    this.altyazilar = const [],
    this.gecAltyazi,
    this.atlamalar = const [],
    this.turkce = false,
    this.kayit,
    this.bas,
    this.videoAnahtari = '',
    this.indirme,
    this.hedef,
  });

  @override
  State<OynaticiSayfasi> createState() => _OynaticiSayfasiState();
}

class _OynaticiSayfasiState extends State<OynaticiSayfasi> {
  late final Player _p = Player(configuration: PlayerConfiguration(title: widget.baslik, bufferSize: 64 * 1024 * 1024));
  late final VideoController _vc = VideoController(_p);
  final List<StreamSubscription> _abonelikler = [];
  Timer? _kayitZamani;
  bool _basaGidildi = false;
  double? _yazilan; // sunucuya en son yazılan dakika (saniye)
  bool _altyaziKarari = false;
  late bool _altyazilarGeldi = widget.gecAltyazi == null;

  /// Videonun içindeki Türkçe altyazılar (öteki diller hiç gösterilmez)
  List<SubtitleTrack>? _gomuluTr;

  /// Yapay zekâ çevirisi: çevrilen altyazının adı ve o ana kadarki satırlar
  String? _ceviriKaynagi;
  List<String?> _ceviriSatirlari = const [];
  String? _seciliHarici; // seçili harici altyazının adı

  /// Elle ayarlanan altyazı gecikmesi (sn, + ise altyazı geç gelir); harici
  /// altyazılarda dosya adıyla, videonun içindekilerde '' anahtarıyla tutulur.
  final Map<String, double> _kaymalar = {};
  double get _gecikme => _kaymalar[_seciliHarici ?? ''] ?? 0;

  /// İndirilen altyazılar; sesten eşitlenince metni düzeltilmişiyle değişir.
  late final List<(String, String)> _altyazilar = [...widget.altyazilar];
  late String _videoAnahtari = widget.videoAnahtari;
  final Set<String> _esitlemeIstendi = {};
  final Set<String> _sesleEsitlendi = {};

  /// Sunucunun bu videoya ait olmadığını bulduğu altyazılar (başka kesim/bölüm)
  final Set<String> _uymuyor = {};
  bool _eskiSunucu = false;
  final GlobalKey<VideoState> _videoKey = GlobalKey<VideoState>();

  void _gecikmeAyarla(double sn) {
    final k = _seciliHarici ?? '';
    _kaymalar[k] = double.parse(sn.clamp(-600.0, 600.0).toStringAsFixed(1));
    _ozellik('sub-delay', _kaymalar[k]!.toString());
  }
  Segment? _atlanacak;

  // ------------------------------------------------ çözünürlük (4K / 1080P / 720P / 480P)
  // Küçük görüntüyü sunucu hazırlar (goruntuHazirla); bu sırada film sürer, hazır olunca
  // oynatıcı aynı dakikadan öteki adrese geçer.

  /// Son seçim: dizinin sonraki bölümü de onunla açılır
  static (String, int) _sonBoy = ('', 0);
  final String _cihaz = 't${DateTime.now().microsecondsSinceEpoch}';
  int _asilBoy = 0; // dosyanın kendi çözünürlüğü (0: henüz bilinmiyor)
  int _boy = 0; // 0: dosyanın kendisi oynuyor
  int _boyBekle = 0;
  int _boyNo = 0;
  bool _geciliyor = false;
  String? _asilSes; // dosyada seçili ses izi
  SubtitleTrack? _asilAltyazi; // dosyada seçili gömülü altyazı
  String? _sonSes; // dosyada en son seçilen izler
  SubtitleTrack? _sonAltyazi;

  static String _boyAdi(int b) => b == 2160 ? '4K' : '${b}P';

  void _eniGeldi(int? en) {
    if (_asilBoy != 0 || _boy != 0 || _geciliyor || en == null || en <= 0 || !mounted) return;
    setState(() => _asilBoy = en > 2000 ? 2160 : en > 1300 ? 1080 : en > 900 ? 720 : 480);
    final (ad, b) = _sonBoy;
    if (widget.hedef?.bolum != null && ad == widget.hedef!.baslik && b > 0 && b < _asilBoy) _boySec(b);
  }

  Future<void> _boySec(int b) async {
    final no = ++_boyNo;
    final bekleyen = _boyBekle != 0;
    final asil = b >= _asilBoy;
    _sonBoy = (widget.hedef!.baslik, asil ? 0 : b);
    setState(() => _boyBekle = 0);
    if (asil) {
      if (_boy != 0) return _asilaDon();
      if (bekleyen) unawaited(goruntuKapat(_cihaz));
      return;
    }
    if (b == _boy && !bekleyen) return;
    if (_boy == 0) _asilSes = _p.state.track.audio.id;
    setState(() => _boyBekle = b);
    bildir(context, '${_boyAdi(b)} hazırlanıyor, film sürüyor…');
    try {
      final ses = int.tryParse(_asilSes ?? '');
      final adres = await goruntuHazirla(
        url: widget.url,
        hash: widget.kayit?.hash ?? '',
        hedef: widget.hedef!,
        boy: b,
        diller: sesKodlari(widget.turkce ? 'tr' : _sesDili ?? ''),
        sesNo: ses != null && ses > 0 ? ses - 1 : null,
        konum: _p.state.position.inMilliseconds / 1000,
        cihaz: _cihaz,
        surer: () => mounted && _boyNo == no,
      );
      if (adres == null || !mounted || _boyNo != no) return;
      setState(() => _boyBekle = 0);
      if (!await _adresDegis(adres, b) && mounted && _boyNo == no) {
        bildir(context, 'Küçük görüntü açılamadı', hata: true);
        await _asilaDon();
      }
    } catch (e) {
      if (!mounted || _boyNo != no) return;
      setState(() => _boyBekle = 0);
      bildir(context, '$e', hata: true);
    }
  }

  Future<void> _asilaDon({bool oynat = false}) async {
    unawaited(goruntuKapat(_cihaz));
    await _adresDegis(widget.url, 0, oynat: oynat);
  }

  int _gecisNo = 0;
  Duration? _gecisYeri; // geçiş sürerken gidilecek dakika
  /// Aynı film başka adresten, aynı dakikadan. Dönen: açıldı mı
  Future<bool> _adresDegis(String adres, int boy, {bool oynat = false}) async {
    final yer = _gecisYeri ?? _p.state.position;
    final oynuyor = oynat || _geciliyor || _p.state.playing;
    if (_boy == 0 && boy == 0 && !_geciliyor) {
      // kopan bağlantı, aynı dosya yeniden açılıyor (oynatıcı biterken seçili izleri unutur)
      _asilSes = _sonSes;
      _asilAltyazi = _seciliHarici == null ? _sonAltyazi : null;
    } else if (_boy == 0 && !_geciliyor) {
      _asilAltyazi = _seciliHarici == null && _p.state.track.subtitle.id != 'no' ? _p.state.track.subtitle : null;
    }
    final altyaziVardi = _asilAltyazi != null;
    setState(() {
      _geciliyor = true;
      _gecisYeri = yer;
      _boy = boy;
    });
    final no = ++_gecisNo;
    var acildi = false;
    try {
      // öteki dosyanın iz numaraları başka
      await _p.setAudioTrack(AudioTrack.auto());
      await _p.setSubtitleTrack(SubtitleTrack.no());
      final hazir = _p.stream.duration.firstWhere((d) => d > Duration.zero).timeout(const Duration(seconds: 60));
      unawaited(hazir.then((_) {}, onError: (_) {}));
      await _p.open(Media(adres, start: yer), play: oynuyor);
      await hazir;
      acildi = true;
    } catch (_) {}
    if (!mounted || no != _gecisNo) return true; // bu arada başka adrese geçildi, o sürdürüyor
    if (acildi) {
      if (boy == 0) {
        final s = _p.state.tracks.audio.where((s) => s.id == _asilSes).toList();
        if (s.isNotEmpty && _asilSes != 'auto') await _p.setAudioTrack(s.first);
      }
      final harici = _altyazilar.where((a) => a.$1 == _seciliHarici).toList();
      if (harici.isNotEmpty) {
        _hariciAltyazi(harici.first);
      } else if (altyaziVardi && boy == 0) {
        await _p.setSubtitleTrack(_asilAltyazi!);
        _gecikmeAyarla(_gecikme);
      } else if (altyaziVardi && _altyazilarGeldi) {
        // videonun içindeki altyazı küçük yayında yok: indirilen Türkçe, o da yoksa çeviri
        final tr = _altyazilar.where((a) => altyaziDili(a.$1) == 'tur' && !_uymuyor.contains(a.$1)).toList();
        if (tr.isNotEmpty) {
          _hariciAltyazi(tr.first);
        } else {
          unawaited(_ceviriBaslat());
        }
      }
    }
    if (mounted) {
      setState(() {
        _geciliyor = false;
        if (acildi) _gecisYeri = null;
      });
    }
    return acildi;
  }

  void _boyMenusu() {
    showModalBottomSheet(
      context: context,
      isScrollControlled: true,
      constraints: const BoxConstraints(maxWidth: 560),
      builder: (c) => SafeArea(
        child: ListView(shrinkWrap: true, children: [
          const ListTile(title: Text('Görüntü', style: TextStyle(fontWeight: FontWeight.w700))),
          for (final b in const [2160, 1080, 720, 480])
            if (b <= _asilBoy)
              ListTile(
                leading: Icon((_boy == 0 ? _asilBoy : _boy) == b ? Icons.check : null),
                title: Text(_boyAdi(b)),
                subtitle: _boyBekle == b ? const Text('Hazırlanıyor…', style: TextStyle(color: R.silik, fontSize: 12)) : null,
                onTap: () {
                  Navigator.pop(c);
                  _boySec(b);
                },
              ),
        ]),
      ),
    );
  }

  /// İki parmakla dışa açınca ekranı doldur (kırparak), içe kapatınca sığdır.
  /// Seçim uygulama açık kaldıkça sonraki videolarda da geçerli.
  static BoxFit _secilenSigdirma = BoxFit.contain;
  final Map<int, Offset> _parmaklar = {};
  double? _ilkAralik;
  double _oran = 1;
  String? _sigdirmaYazisi;
  Timer? _yaziZamani;

  double _aralik() {
    final p = _parmaklar.values.toList();
    return (p[0] - p[1]).distance;
  }

  void _parmakIndi(PointerDownEvent e) {
    _parmaklar[e.pointer] = e.position;
    if (_parmaklar.length == 2) {
      _ilkAralik = _aralik();
      _oran = 1;
    }
  }

  void _parmakOynadi(PointerMoveEvent e) {
    if (!_parmaklar.containsKey(e.pointer)) return;
    _parmaklar[e.pointer] = e.position;
    if (_parmaklar.length == 2 && _ilkAralik != null && _ilkAralik! > 0) _oran = _aralik() / _ilkAralik!;
  }

  void _parmakKalkti(PointerEvent e) {
    final ikiParmakti = _parmaklar.length == 2 && _ilkAralik != null;
    _parmaklar.remove(e.pointer);
    if (!ikiParmakti) return;
    _ilkAralik = null;
    BoxFit? yeni;
    if (_oran > 1.12) yeni = BoxFit.cover;
    if (_oran < 0.9) yeni = BoxFit.contain;
    if (yeni == null || yeni == _secilenSigdirma) return;
    _yaziZamani?.cancel();
    setState(() {
      _secilenSigdirma = yeni!;
      _sigdirmaYazisi = yeni == BoxFit.cover ? 'Ekranı doldur' : 'Sığdır';
    });
    _yaziZamani = Timer(const Duration(milliseconds: 1200), () {
      if (mounted) setState(() => _sigdirmaYazisi = null);
    });
  }

  /// Açık oynatıcı sayısı: sonraki bölüme geçerken yenisi eskisi kapanmadan açılır
  static int _acik = 0;

  /// Oynatıcı kapandı: ekran serbest kalır. iPhone kendiliğinden dike dönmez (döndürme
  /// kilidi açıkken yan kalır), önce dik istenir.
  static Future<void> _ekraniBirak() async {
    if (--_acik > 0) return;
    unawaited(SystemChrome.setEnabledSystemUIMode(SystemUiMode.edgeToEdge));
    if (Platform.isIOS) {
      await SystemChrome.setPreferredOrientations([DeviceOrientation.portraitUp]);
      await Future<void>.delayed(const Duration(milliseconds: 700));
      if (_acik > 0) return;
    }
    await SystemChrome.setPreferredOrientations([]);
  }

  @override
  void initState() {
    super.initState();
    _acik++;
    SystemChrome.setEnabledSystemUIMode(SystemUiMode.immersiveSticky);
    SystemChrome.setPreferredOrientations([DeviceOrientation.landscapeLeft, DeviceOrientation.landscapeRight]);
    _ac();
  }

  Future<void> _ozellik(String ad, String deger) async {
    try {
      await (_p.platform as dynamic).setProperty(ad, deger);
    } catch (_) {}
  }

  Future<void> _ac() async {
    await _ozellik('slang', 'tr,tur,tr-TR');
    final ses = _sesDili;
    // altyazılıda hep yapımın kendi dili, dublajda Türkçe
    await _ozellik('alang',
        widget.turkce || widget.sesUrl != null || ses == 'tr' ? 'tr,tur,tr-TR' : (ses != null ? sesKodlari(ses).join(',') : ''));
    // dublajda gömülü Türkçe altyazı kendiliğinden açılmasın
    if (_dublaj) await _ozellik('subs-with-matching-audio', 'no');
    await _ozellik('demuxer-max-bytes', '${96 * 1024 * 1024}');
    await _ozellik('demuxer-readahead-secs', '30');
    await _ozellik('network-timeout', '60');
    if (widget.sesKayma != 0) await _ozellik('audio-delay', widget.sesKayma.toStringAsFixed(3));

    _abonelikler.add(_p.stream.duration.listen((d) {
      if (!_basaGidildi && d > Duration.zero) {
        _basaGidildi = true;
        final b = widget.bas;
        if (b != null && b > 0 && b < d.inSeconds - 30) _p.seek(Duration(milliseconds: (b * 1000).round()));
      }
    }));
    if (widget.hedef != null && widget.sesUrl == null && widget.indirme == null) {
      _abonelikler.add(_p.stream.width.listen(_eniGeldi));
    }
    _abonelikler.add(_p.stream.tracks.listen((t) {
      if (_boy == 0) _altyaziSec(t);
    }));
    _abonelikler.add(_p.stream.track.listen((t) {
      if (_boy != 0 || _geciliyor) return;
      if (t.audio.id != 'auto') _sonSes = t.audio.id;
      if (t.subtitle.id != 'auto') _sonAltyazi = t.subtitle.id == 'no' ? null : t.subtitle;
    }));
    _abonelikler.add(_p.stream.error.listen((e) {
      if (!mounted || e.isEmpty) return;
      // ses biçimi çözülemedi (ör. Dolby TrueHD): dosyadaki başka ses izine geç
      if (e.contains('decoder') && _baskaSesIzi()) return;
      bildir(context, 'Oynatma hatası: $e', hata: true);
    }));
    _abonelikler.add(_p.stream.completed.listen((bitti) {
      if (!bitti || _geciliyor) return;
      // küçük yayın yarıda koptu: film bitmedi, kendisinden sürer
      if (_boy != 0 && _p.state.position < _p.state.duration - const Duration(seconds: 30)) {
        bildir(context, 'Küçük görüntü koptu, filmin kendisi açılıyor');
        _boyNo++;
        _asilaDon(oynat: true);
        return;
      }
      // dosya bitmeden kesildiyse (bağlantı koptu) bölüm bitmiş sayılmaz, aynı yerden yeniden açılır
      final kalan = _p.state.duration - _p.state.position;
      final ilerledi = (_p.state.position - _kopmaYeri).inSeconds.abs() > 5; // hep aynı yerde bitiyorsa dosya oraya kadardır
      if (_boy == 0 && widget.indirme == null && kalan > const Duration(minutes: 1) && ilerledi) {
        _kopmaYeri = _p.state.position;
        _kaydet();
        if (widget.sesUrl == null) {
          bildir(context, 'Bağlantı koptu, kaldığı yerden açılıyor');
          unawaited(_adresDegis(widget.url, 0, oynat: true));
        } else {
          bildir(context, 'Bağlantı koptu. Geri dönüp yeniden aç, kaldığın yerden sürer.', hata: true);
        }
        return;
      }
      _kaydet();
      // bölüm bitti: sayaç iptal edilmediyse sonrakine geç
      final nx = _sonraki;
      if (nx != null && !_sayacIptal && !_gecildi) _bolumeGec(nx);
    }));
    // resmî Türkçe bölümün sonrakisi dizinin asıl bölümü değildir: kendiliğinden geçilmez
    if (widget.kayit?.bolum != null && widget.kayit?.resmi == null) {
      _bolumleriYukle();
      _abonelikler.add(_p.stream.position.listen(_jenerikKontrol));
    }
    if (widget.atlamalar.isNotEmpty) {
      _abonelikler.add(_p.stream.position.listen((pos) {
        final s = pos.inMilliseconds / 1000;
        Segment? bul;
        for (final g in widget.atlamalar) {
          if (s >= g.bas && s < g.son - 1) bul = g;
        }
        if (bul != _atlanacak && mounted) setState(() => _atlanacak = bul);
      }));
    }

    await _p.open(Media(widget.url));
    if (widget.sesUrl != null) {
      await _p.setAudioTrack(AudioTrack.uri(widget.sesUrl!, title: 'Ses', language: 'tr'));
      if (widget.sesIz > 0) await _ayriSesIzi(widget.sesIz);
    }
    final gec = widget.gecAltyazi;
    if (gec != null) {
      unawaited(_gecAltyazilar(gec));
    } else {
      _esitlemeBaslat();
    }
    if (widget.kayit != null) {
      _kayitZamani = Timer.periodic(const Duration(seconds: 15), (_) => _kaydet());
    }
  }

  /// Eklenen ses dosyasının içinden istenen ses seçilir; oynatıcı kendiliğinden ilkini çalar.
  Future<void> _ayriSesIzi(int sira) async {
    try {
      final p = _p.platform as dynamic;
      Future<String> oku(String ad) async => '${await p.getProperty(ad)}';
      final ayri = <String>[];
      final n = int.tryParse(await oku('track-list/count')) ?? 0;
      for (var i = 0; i < n; i++) {
        if (await oku('track-list/$i/type') == 'audio' && await oku('track-list/$i/external') == 'yes') {
          ayri.add(await oku('track-list/$i/id'));
        }
      }
      if (sira < ayri.length) await _ozellik('aid', ayri[sira]);
    } catch (_) {}
  }

  String? get _sesDili => widget.kayit?.sesDili;
  bool get _dublaj => !widget.turkce && _sesDili == 'tr';

  void _esitlemeBaslat() {
    if ((widget.sesUrl == null || widget.gecAltyazi != null) && widget.indirme == null && _altyazilar.isNotEmpty && !widget.turkce) _esitlemeDongusu();
  }

  /// Film altyazıların inmesini beklemez: gelince eklenir ve uygun olanı seçilir.
  Future<void> _gecAltyazilar(Future<(List<(String, String)>, String)> gelecek) async {
    final (liste, anahtar) = await gelecek;
    if (!mounted) return;
    setState(() {
      _videoAnahtari = anahtar;
      _altyazilar.addAll(liste);
      _altyazilarGeldi = true;
      _sonKonusmaGecerli = false;
    });
    _altyaziSec(_p.state.tracks);
    _esitlemeBaslat();
  }

  // ------------------------------------------------ dizi: bölümler ve sonraki bölüm

  /// Dizinin bölümleri (sezon > 0, sıralı); film ya da yüklenemediyse boş
  List<Bolum> _bolumler = const [];
  int? _geriSayim; // jenerikte "Sonraki bölüm" sayacı (3..1); null: kapalı
  Timer? _sayac;
  bool _sayacIptal = false;
  bool _gecildi = false;
  Duration _kopmaYeri = Duration.zero;
  double? _sonKonusmaOnbellek;
  bool _sonKonusmaGecerli = false;

  Future<void> _bolumleriYukle() async {
    final k = widget.kayit;
    if (k == null || k.bolum == null || k.metaId.isEmpty) return;
    try {
      final d = await detay(k.onizleme);
      final l = d.bolumler.where((b) => b.sezon > 0).toList()
        ..sort((a, b) => a.sezon != b.sezon ? a.sezon.compareTo(b.sezon) : a.no.compareTo(b.no));
      if (mounted && l.length > 1) setState(() => _bolumler = l);
    } catch (_) {
      // internet yok: telefondaki indirilmiş bölümler arasında gezilir
      final l = [
        for (final x in Indirmeler.i.dizininBolumleri(k.metaId))
          if (x.bitti) Bolum(x.kayit.sezon!, x.kayit.bolum!, x.bolumAdi, null, null, x.hedef),
      ];
      if (mounted && l.length > 1) setState(() => _bolumler = l);
    }
  }

  Bolum? get _onceki {
    final i = _bolumler.indexWhere(_buBolum);
    return i > 0 ? _bolumler[i - 1] : null;
  }

  bool _buBolum(Bolum b) => b.sezon == widget.kayit?.sezon && b.no == widget.kayit?.bolum;

  Bolum? get _sonraki {
    final i = _bolumler.indexWhere(_buBolum);
    return i >= 0 && i + 1 < _bolumler.length ? _bolumler[i + 1] : null;
  }

  double? get _sonKonusma {
    if (!_sonKonusmaGecerli) {
      double? son;
      for (final a in _altyazilar) {
        if (_uymuyor.contains(a.$1)) continue;
        final t = sonKonusma(a.$2);
        if (t != null && (son == null || t > son)) son = t;
      }
      _sonKonusmaOnbellek = son;
      _sonKonusmaGecerli = true;
    }
    return _sonKonusmaOnbellek;
  }

  /// Jenerik geldiyse 3 saniye sayıp sonraki bölüme geçer.
  void _jenerikKontrol(Duration pos) {
    if (_gecildi || _bolumler.isEmpty || !mounted) return;
    final nx = _sonraki;
    if (nx == null) return;
    final js = jenerikBasi(_p.state.duration.inMilliseconds / 1000, widget.atlamalar, _sonKonusma);
    if (js == null) return;
    final s = pos.inMilliseconds / 1000;
    if (s < js) {
      if (_geriSayim != null) {
        _sayac?.cancel();
        setState(() => _geriSayim = null);
      }
      if (s < js - 5) _sayacIptal = false;
      return;
    }
    if (_sayacIptal || _geriSayim != null || !_p.state.playing || !_enUstte) return;
    setState(() => _geriSayim = 3);
    _sayac?.cancel();
    _sayac = Timer.periodic(const Duration(seconds: 1), (t) {
      if (!mounted || _geriSayim == null) return t.cancel();
      if (!_p.state.playing || !_enUstte) return; // duraklatılınca ve menü açıkken bekler
      final kalan = _geriSayim! - 1;
      if (kalan <= 0) {
        t.cancel();
        _bolumeGec(nx);
      } else {
        setState(() => _geriSayim = kalan);
      }
    });
  }

  /// Üstünde açık menü ya da pencere yok
  bool get _enUstte => ModalRoute.of(context)?.isCurrent ?? true;

  /// Oynatıcı kapanır; üstünde açık kalmış menü varsa o da (yoksa yalnız menü kapanır, oynatıcı altta kalırdı).
  NavigatorState _kapat() {
    final nav = Navigator.of(context, rootNavigator: true);
    final rota = ModalRoute.of(context);
    nav.popUntil((r) => r == rota || r.isFirst);
    return nav..pop();
  }

  void _sayaciIptal() {
    _sayac?.cancel();
    setState(() {
      _geriSayim = null;
      _sayacIptal = true;
    });
  }

  /// Seçilen bölümün en iyi kaynağını bulup açar (bulunamazsa kaynak listesi).
  Future<void> _bolumeGec(Bolum b) async {
    if (_gecildi) return;
    _gecildi = true;
    _sayac?.cancel();
    if (mounted) setState(() => _geriSayim = null);
    await _p.pause();
    await _kaydet();
    if (!mounted) return;
    final yerel = Indirmeler.i.bul(b.hedef.anahtar);
    if (yerel != null && yerel.bitti) {
      final nav = _kapat();
      await indirileniOynat(nav.context, yerel);
      return;
    }
    final h = b.hedef
      ..turkce = widget.turkce
      ..sesDili = _sesDili;
    final on = widget.kayit!.onizleme;
    final iptal = Iptal();
    final k = await showDialog<Kaynakli?>(
      context: context,
      useRootNavigator: true,
      barrierDismissible: false,
      builder: (_) => _EnIyiKaynak(h, on, iptal),
    );
    if (!mounted) return;
    if (iptal.iptal) {
      _gecildi = false;
      _sayacIptal = true; // vazgeçildi: sayaç hemen yeniden başlamasın
      if (!_p.state.completed) _p.play();
      return;
    }
    final nav = _kapat();
    if (k != null) {
      await izle(nav.context, h, k, on);
    } else {
      await kaynakSec(nav.context, h, on);
    }
  }

  void _bolumMenusu() {
    var sezon = widget.kayit?.sezon ?? _bolumler.first.sezon;
    final sezonlar = _bolumler.map((b) => b.sezon).toSet().toList();
    showModalBottomSheet<Bolum>(
      context: context,
      useRootNavigator: true,
      isScrollControlled: true,
      backgroundColor: R.yuzey,
      constraints: const BoxConstraints(maxWidth: 560),
      shape: const RoundedRectangleBorder(borderRadius: BorderRadius.vertical(top: Radius.circular(18))),
      builder: (c) => StatefulBuilder(builder: (c, yenile) {
        final liste = _bolumler.where((b) => b.sezon == sezon).toList();
        final secili = liste.indexWhere(_buBolum);
        return SizedBox(
          height: MediaQuery.sizeOf(c).height * 0.8,
          child: Column(children: [
            if (sezonlar.length > 1)
              SizedBox(
                height: 56,
                child: ListView(
                  scrollDirection: Axis.horizontal,
                  padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
                  children: [
                    for (final s in sezonlar)
                      Padding(
                        padding: const EdgeInsets.only(right: 8),
                        child: ChoiceChip(
                          label: Text('Sezon $s'),
                          selected: s == sezon,
                          onSelected: (_) => yenile(() => sezon = s),
                        ),
                      ),
                  ],
                ),
              )
            else
              _AltBaslik('Sezon $sezon'),
            Expanded(
              child: ListView.builder(
                controller: ScrollController(initialScrollOffset: secili > 2 ? (secili - 2) * 56.0 : 0),
                itemCount: liste.length,
                itemExtent: 56,
                itemBuilder: (c, i) {
                  final b = liste[i];
                  final bu = _buBolum(b);
                  return ListTile(
                    leading: bu
                        ? const Icon(Icons.play_arrow, color: R.metin)
                        : Text('${b.no}', style: const TextStyle(color: R.soluk, fontSize: 15)),
                    minLeadingWidth: 24,
                    title: Text(b.baslik.isEmpty ? 'Bölüm ${b.no}' : b.baslik,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(color: bu ? R.metin : R.soluk, fontWeight: bu ? FontWeight.w700 : FontWeight.w400)),
                    onTap: () => Navigator.pop(c, bu ? null : b),
                  );
                },
              ),
            ),
          ]),
        );
      }),
    ).then((b) {
      if (b != null && mounted) _bolumeGec(b);
    });
  }

  final Set<String> _denenenSesler = {};

  /// Çözülemeyen ses izinden sonraki ilk denenmemiş ses izine geçer. Dönen: geçildi mi.
  bool _baskaSesIzi() {
    if (widget.sesUrl != null) return false;
    final simdiki = _p.state.track.audio.id;
    _denenenSesler.add(simdiki);
    // önce beklenen dildeki öteki iz
    final kodlar = sesKodlari(widget.turkce ? 'tr' : _sesDili ?? '');
    bool bekl(AudioTrack s) => kodlar.contains((s.language ?? '').toLowerCase());
    final izler = _p.state.tracks.audio;
    for (final s in [...izler.where(bekl), ...izler.where((s) => !bekl(s))]) {
      if (s.id == 'auto' || s.id == 'no' || _denenenSesler.contains(s.id)) continue;
      _denenenSesler.add(s.id);
      _p.setAudioTrack(s);
      bildir(context, 'Bu ses biçimi telefonda çalınamıyor, başka ses izine geçildi${s.language != null ? ' (${s.language})' : ''}');
      return true;
    }
    return false;
  }

  /// Altyazı: Türk yapımında ve dublajda kapalı. Değilse önce videonun içindeki Türkçe
  /// (zamanlaması kesin doğru), sonra indirilen Türkçe; o da yoksa yapay zekâ çevirir.
  /// Başka dilde altyazı hiç açılmaz.
  void _altyaziSec(Tracks t) {
    if (_altyaziKarari) return;
    if (t.video.length <= 2 && t.audio.length <= 2) return; // izler henüz gelmedi ("auto"/"no")
    if (_gomuluTr == null) {
      final gomulu = _gomuluTr = [
        for (final s in t.subtitle)
          if (['tr', 'tur', 'tr-tr'].contains((s.language ?? '').toLowerCase())) s,
      ];
      if (widget.turkce || _turkceSesVar(t)) {
        _altyaziKarari = true;
        _p.setSubtitleTrack(SubtitleTrack.no());
        return;
      }
      if (_dublaj) bildir(context, 'Bu kopyada Türkçe ses yok, altyazılı açılıyor');
      final eksik = RegExp('forced|sign|song|zorunlu', caseSensitive: false); // yalnız tabela/yabancı replik
      final tam = gomulu.where((s) => !eksik.hasMatch(s.title ?? '')).toList();
      // oynatıcı "varsayılan" işaretli yabancı altyazıyı kendiliğinden açmasın
      _p.setSubtitleTrack(tam.isEmpty ? SubtitleTrack.no() : tam.first);
      if (tam.isNotEmpty) {
        _altyaziKarari = true;
        return;
      }
    }
    if (!_altyazilarGeldi) return;
    _altyaziKarari = true;
    if (widget.sesUrl != null) return;
    final tr = _altyazilar.where((a) => altyaziDili(a.$1) == 'tur').toList();
    if (tr.isNotEmpty) {
      _hariciAltyazi(tr.first);
    } else {
      _ceviriBaslat();
    }
  }

  /// Dublajla izleniyor ve videoda gerçekten Türkçe ses var mı
  bool _turkceSesVar(Tracks t) {
    if (!_dublaj) return false;
    if (widget.sesUrl != null) return true; // Türkçe ses ayrı dosyadan ekleniyor
    // dil etiketi olmayan sesde kopyanın adına güvenilir
    final sesler = t.audio.where((s) => s.id != 'auto' && s.id != 'no').map((s) => (s.language ?? '').toLowerCase());
    return sesler.any((l) => ['', 'und', 'tr', 'tur', 'tr-tr'].contains(l));
  }

  /// Türkçe altyazı yok (ya da hiçbiri uymadı): İngilizcesi sunucuda parça parça çevrilir.
  Future<void> _ceviriBaslat() async {
    if (_ceviriKaynagi != null) return;
    final kaynak = _altyazilar.where((a) => altyaziDili(a.$1) != 'tur' && !_uymuyor.contains(a.$1)).toList();
    final satirlar = kaynak.isEmpty ? const <SrtSatir>[] : srtSatirlari(kaynak.first.$2);
    if (satirlar.isEmpty) {
      if (widget.kayit != null && _seciliHarici == null) bildir(context, 'Türkçe altyazı bulunamadı');
      return;
    }
    _ceviriKaynagi = kaynak.first.$1;
    bildir(context, 'Türkçe altyazı hazırlanıyor…');
    try {
      await altyaziCevir(
        satirlar: satirlar,
        konum: () => _basaGidildi ? _p.state.position.inMilliseconds / 1000 : widget.bas ?? 0,
        surer: () => mounted,
        cevir: (l, o) => satirlariCevir(l, widget.kayit?.baslik ?? widget.baslik, o),
        guncelle: (m, _) {
          final ilk = _ceviriSatirlari.isEmpty;
          _ceviriSatirlari = m;
          _ceviriYaz(ilk: ilk);
        },
      );
    } catch (e) {
      // telefondan internetsiz izlenirken çeviri yapılamaması olağan
      if (mounted && widget.indirme == null) bildir(context, 'Türkçe altyazı hazırlanamadı: $e', hata: true);
    }
  }

  /// Çeviriyi, kaynağının (sese göre düzeltilmiş) güncel zamanlarıyla oynatıcıya verir.
  void _ceviriYaz({bool ilk = false}) {
    final k = _altyazilar.indexWhere((a) => a.$1 == _ceviriKaynagi);
    if (k < 0 || !mounted) return;
    final satirlar = srtSatirlari(_altyazilar[k].$2);
    if (satirlar.length != _ceviriSatirlari.length) return;
    final d = (yapayAltyazi, srtYaz(satirlar, _ceviriSatirlari));
    final i = _altyazilar.indexWhere((a) => a.$1 == yapayAltyazi);
    setState(() => i < 0 ? _altyazilar.add(d) : _altyazilar[i] = d);
    if (ilk && !_elleSecildi) {
      _hariciAltyazi(d);
    } else if (_seciliHarici == yapayAltyazi) {
      _p.setSubtitleTrack(SubtitleTrack.data(d.$2, title: altyaziAdi(d.$1), language: 'tur'));
      _gecikmeAyarla(_gecikme);
    }
  }

  /// Kullanıcı menüden seçim yaptı (kapattı ya da başka altyazı açtı)
  bool _elleSecildi = false;

  void _hariciAltyazi((String, String) a) {
    _p.setSubtitleTrack(SubtitleTrack.data(a.$2, title: altyaziAdi(a.$1), language: altyaziDili(a.$1)));
    setState(() => _seciliHarici = a.$1);
    _gecikmeAyarla(_gecikme);
    if (_eskiSunucu) _sesleEsitle(a);
  }

  /// Sunucu videonun sesini arka planda baştan sona dinler; altyazılar parça
  /// parça (reklam arası/kesim farkları dahil) oturtulur. Dinleme bitene kadar
  /// birkaç saniyede bir sorulur, her seferinde o ana kadarki en iyi sonuç
  /// uygulanır. Sonuç ortak hafızada kalır: sonra açanlara baştan düzgün gelir.
  /// Oynatma bunu beklemez; düzeltme oynarken yerine oturur.
  Future<void> _esitlemeDongusu() async {
    final ilk = [..._altyazilar]; // sunucunun verdiği metinler (kimlik bunlara göre)
    // başlangıç yeri oturana kadar yalnız her dilin ilk altyazısı sorulur (küçük istek, çabuk yanıt)
    final diller = <String>{};
    final az = [for (final a in ilk) if (diller.add(altyaziDili(a.$1))) a];
    final basladi = DateTime.now();
    var hazir = false;
    var bekle = const Duration(milliseconds: 300);
    var hata = 0;
    while (mounted) {
      await Future.delayed(bekle);
      if (!mounted) return;
      final hepsi = hazir || az.length == ilk.length;
      final konum = _basaGidildi || (widget.bas ?? 0) <= 0 ? _p.state.position.inMilliseconds / 1000 : widget.bas;
      final r = await altyazilariEsitle(widget.url, _videoAnahtari, widget.bas ?? 0, hepsi ? ilk : az, konum: konum);
      if (!mounted) return;
      if (r == null) {
        if (++hata >= 8) return;
        bekle = const Duration(seconds: 20);
        continue;
      }
      final (durum, sonuclar, yeriHazir) = r;
      if (durum == 'eski') {
        // sunucu henüz güncellenmemiş: eski tek seferlik eşitleme
        _eskiSunucu = true;
        final sec = _seciliHarici;
        final a = _altyazilar.where((x) => x.$1 == sec).toList();
        if (a.isNotEmpty) _sesleEsitle(a.first);
        return;
      }
      _sonuclariUygula(sonuclar);
      if (durum != 'dinleniyor' && hepsi) return;
      hata = 0;
      final gecen = DateTime.now().difference(basladi);
      final once = hazir;
      hazir = hazir || yeriHazir || gecen > const Duration(seconds: 30);
      bekle = !hazir
          ? const Duration(milliseconds: 1500)
          : !once
              ? const Duration(milliseconds: 500) // yedek altyazılar hemen sorulsun
              : Duration(seconds: gecen < const Duration(minutes: 1) ? 4 : 12);
    }
  }

  void _sonuclariUygula(List<EsitlemeSonucu> liste) {
    var degisti = false;
    for (final s in liste) {
      if (s.uymuyor) {
        degisti |= _uymuyor.add(s.ad);
        continue;
      }
      degisti |= _uymuyor.remove(s.ad);
      final yeni = s.srt;
      if (yeni == null) continue;
      final i = _altyazilar.indexWhere((x) => x.$1 == s.ad);
      if (i < 0 || _altyazilar[i].$2 == yeni) continue;
      if ((_kaymalar[s.ad] ?? 0) != 0) continue; // elle ayarladıysa dokunma
      _altyazilar[i] = (s.ad, yeni);
      _sonKonusmaGecerli = false;
      _sesleEsitlendi.add(s.ad);
      degisti = true;
      if (s.ad == _ceviriKaynagi && _ceviriSatirlari.isNotEmpty) _ceviriYaz();
      if (_seciliHarici == s.ad) {
        _p.setSubtitleTrack(SubtitleTrack.data(yeni, title: altyaziAdi(s.ad), language: altyaziDili(s.ad)));
        _gecikmeAyarla(_gecikme);
      }
    }
    // seçili altyazı bu videoya uymuyorsa uyan başka Türkçeye geç; o da yoksa çevir
    final sec = _seciliHarici;
    if (sec != null && _uymuyor.contains(sec)) {
      final uyan = _altyazilar.where((a) => altyaziDili(a.$1) == 'tur' && !_uymuyor.contains(a.$1)).toList();
      if (uyan.isNotEmpty) {
        _hariciAltyazi(uyan.first);
        if (mounted) bildir(context, 'Altyazı bu videoya uymuyordu, ${altyaziAdi(uyan.first.$1)} açıldı');
      } else if (!_elleSecildi) {
        _ceviriBaslat();
      }
    }
    if (degisti && mounted) setState(() {});
  }

  /// Eski sunucu için: seçilen altyazıyı bir kez sesle eşitletir.
  /// Kullanıcı bu arada elle kaydırdıysa onun ayarına dokunulmaz.
  Future<void> _sesleEsitle((String, String) a) async {
    if (widget.sesUrl != null || !_esitlemeIstendi.add(a.$1)) return;
    final yeni = await altyaziEsitle(widget.url, _videoAnahtari, a.$1, a.$2);
    if (yeni == null || !mounted) return;
    final i = _altyazilar.indexWhere((x) => x.$1 == a.$1);
    if (i < 0 || (_kaymalar[a.$1] ?? 0) != 0) return;
    final d = (a.$1, yeni);
    _altyazilar[i] = d;
    _sonKonusmaGecerli = false;
    _sesleEsitlendi.add(a.$1);
    if (_seciliHarici == a.$1) {
      _p.setSubtitleTrack(SubtitleTrack.data(d.$2, title: altyaziAdi(d.$1), language: altyaziDili(d.$1)));
    }
    setState(() {});
  }

  void _gomuluSec(SubtitleTrack s) {
    if (_boy != 0) _asilAltyazi = null;
    _altyaziKarari = _elleSecildi = true; // sonradan inen altyazı kullanıcının seçimini değiştirmesin
    _p.setSubtitleTrack(s);
    setState(() => _seciliHarici = null);
    _gecikmeAyarla(_gecikme);
  }

  Future<void> _kaydet() async {
    final k = widget.kayit;
    if (k == null || _geciliyor) return;
    final pos = _p.state.position.inMilliseconds / 1000;
    final dur = _p.state.duration.inMilliseconds / 1000;
    if (dur <= 0 || pos <= 0) return;
    // duraklatılmış telefon aynı dakikayı yazıp durmasın: başka cihazda ilerlenen yeri geri alıyordu
    if (!_basaGidildi || (_yazilan != null && (pos - _yazilan!).abs() < 1)) return;
    k.konum = pos;
    k.sure = dur;
    if (widget.indirme != null) Indirmeler.i.konumKaydet(widget.indirme!, pos, dur);
    if (await gecmiseYaz(k)) _yazilan = pos;
  }

  @override
  void dispose() {
    _kayitZamani?.cancel();
    _yaziZamani?.cancel();
    _sayac?.cancel();
    _kaydet();
    if (_boy != 0 || _boyBekle != 0) goruntuKapat(_cihaz);
    // izlenip bitirilen indirme telefonda yer kaplamasın (ayar açıksa)
    if (widget.indirme != null) Indirmeler.i.izlendiyseSil(widget.indirme!);
    // Elle kaydırılan indirilmiş altyazılar ortak hafızaya bildirilir
    for (final e in _kaymalar.entries) {
      if (e.key.isNotEmpty) altyaziKaymasiBildir(_videoAnahtari, e.key, e.value);
    }
    for (final a in _abonelikler) {
      a.cancel();
    }
    _p.dispose();
    _ekraniBirak();
    super.dispose();
  }

  String _izAdi(String? baslik, String? dil, String id) {
    final parca = [if (baslik != null && baslik.isNotEmpty) baslik, if (dil != null && dil.isNotEmpty) dil.toUpperCase()];
    return parca.isEmpty ? 'İz $id' : parca.join(' · ');
  }

  void _altyaziMenusu() {
    // küçük görüntüde dosyanın içindeki altyazılar yok
    final gomulu = _boy != 0 ? const <SubtitleTrack>[] : _gomuluTr ?? const <SubtitleTrack>[];
    final inen = _altyazilar.where((a) => altyaziDili(a.$1) == 'tur').toList();
    final secili = _p.state.track.subtitle;
    showModalBottomSheet(
      context: context,
      isScrollControlled: true,
      constraints: const BoxConstraints(maxWidth: 560),
      builder: (c) => SafeArea(
        child: ConstrainedBox(
          constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(c).height * 0.85),
          child: ListView(shrinkWrap: true, children: [
            const ListTile(title: Text('Altyazı', style: TextStyle(fontWeight: FontWeight.w700))),
            ListTile(
              leading: Icon(secili.id == 'no' ? Icons.check : null),
              title: const Text('Kapalı'),
              onTap: () {
                _gomuluSec(SubtitleTrack.no());
                Navigator.pop(c);
              },
            ),
            if (secili.id != 'no' || _seciliHarici != null) _zamanlama(),
            _gorunum(),
            if (inen.isNotEmpty) const _AltBaslik('İndirilen altyazılar'),
            for (final a in inen)
              ListTile(
                leading: Icon(_seciliHarici == a.$1 ? Icons.check : null),
                title: Text(altyaziAdi(a.$1)),
                subtitle: _uymuyor.contains(a.$1)
                    ? const Text('Bu videoya uymuyor', style: TextStyle(color: R.tehlike, fontSize: 12))
                    : _sesleEsitlendi.contains(a.$1)
                        ? const Text('Sese göre eşitlendi', style: TextStyle(color: R.silik, fontSize: 12))
                        : null,
                onTap: () {
                  _altyaziKarari = _elleSecildi = true;
                  _hariciAltyazi(a);
                  Navigator.pop(c);
                },
              ),
            if (gomulu.isNotEmpty) const _AltBaslik('Videonun içindekiler'),
            for (final s in gomulu)
              ListTile(
                leading: Icon(_seciliHarici == null && secili.id == s.id ? Icons.check : null),
                title: Text(_izAdi(s.title, s.language, s.id)),
                onTap: () {
                  _gomuluSec(s);
                  Navigator.pop(c);
                },
              ),
          ]),
        ),
      ),
    );
  }

  /// Altyazı erken/geç geliyorsa elle kaydırma.
  Widget _zamanlama() => StatefulBuilder(builder: (c, yenile) {
        Widget d(String yazi, double fark) => Padding(
              padding: const EdgeInsets.only(right: 6),
              child: OutlinedButton(
                style: OutlinedButton.styleFrom(padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8)),
                onPressed: () {
                  _gecikmeAyarla(_gecikme + fark);
                  yenile(() {});
                },
                child: Text(yazi),
              ),
            );
        final g = _gecikme;
        final metin = g.abs() < 0.05 ? 'Zamanlama: tam' : 'Zamanlama: ${g > 0 ? '+' : ''}${g.toStringAsFixed(1)} sn';
        return Padding(
          padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(metin, style: const TextStyle(fontWeight: FontWeight.w600)),
            const Text('Altyazı erken geliyorsa +, geç geliyorsa − ile kaydır.',
                style: TextStyle(color: R.silik, fontSize: 12)),
            const SizedBox(height: 8),
            SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Row(children: [
                d('−0,5', -0.5),
                d('−0,1', -0.1),
                d('+0,1', 0.1),
                d('+0,5', 0.5),
                TextButton(
                  onPressed: () {
                    _gecikmeAyarla(0);
                    yenile(() {});
                  },
                  child: const Text('Sıfırla'),
                ),
              ]),
            ),
          ]),
        );
      });

  /// Altyazı boyutu ve konumu (ayarlara kaydedilir, sonraki videolarda da geçerli).
  Widget _gorunum() => StatefulBuilder(builder: (c, yenile) {
        final o = Api.i.oturum;
        Widget satir(String baslik, String deger, VoidCallback eksi, VoidCallback arti) => Padding(
              padding: const EdgeInsets.only(bottom: 6),
              child: Row(children: [
                Expanded(child: Text(baslik, style: const TextStyle(fontWeight: FontWeight.w600))),
                IconButton.outlined(onPressed: eksi, icon: const Icon(Icons.remove, size: 18)),
                SizedBox(width: 72, child: Text(deger, textAlign: TextAlign.center)),
                IconButton.outlined(onPressed: arti, icon: const Icon(Icons.add, size: 18)),
              ]),
            );
        void degistir({double? boyut, int? konum}) {
          if (boyut != null) o.altyaziBoyut = double.parse(boyut.clamp(0.5, 2.5).toStringAsFixed(2));
          if (konum != null) o.altyaziKonum = konum.clamp(0, 45);
          o.kaydet();
          yenile(() {});
          setState(() {});
          _videoKey.currentState?.setSubtitleViewPadding(_altyaziBosluk());
        }

        return Padding(
          padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            satir('Boyut', '%${(o.altyaziBoyut * 100).round()}', () => degistir(boyut: o.altyaziBoyut - 0.1),
                () => degistir(boyut: o.altyaziBoyut + 0.1)),
            satir('Konum', o.altyaziKonum == 0 ? 'En alt' : '%${o.altyaziKonum}',
                () => degistir(konum: o.altyaziKonum - 3), () => degistir(konum: o.altyaziKonum + 3)),
          ]),
        );
      });

  EdgeInsets _altyaziBosluk() {
    final h = MediaQuery.sizeOf(context).height;
    return EdgeInsets.fromLTRB(16, 0, 16, 24 + h * Api.i.oturum.altyaziKonum / 100);
  }

  SubtitleViewConfiguration _altyaziGorunumu() => SubtitleViewConfiguration(
        style: TextStyle(
          height: 1.4,
          fontSize: 32.0 * Api.i.oturum.altyaziBoyut,
          letterSpacing: 0.0,
          wordSpacing: 0.0,
          color: const Color(0xffffffff),
          fontWeight: FontWeight.normal,
          backgroundColor: const Color(0xaa000000),
        ),
        padding: _altyaziBosluk(),
      );

  void _sesMenusu() {
    final izler = _p.state.tracks.audio.where((s) => s.id != 'auto' && s.id != 'no').toList();
    final secili = _p.state.track.audio;
    showModalBottomSheet(
      context: context,
      isScrollControlled: true,
      constraints: const BoxConstraints(maxWidth: 560),
      builder: (c) => SafeArea(
        child: ConstrainedBox(
          constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(c).height * 0.85),
          child: ListView(shrinkWrap: true, children: [
            const ListTile(title: Text('Ses', style: TextStyle(fontWeight: FontWeight.w700))),
            if (izler.isEmpty) const ListTile(title: Text('Tek ses izi var')),
            for (final s in izler)
              ListTile(
                leading: Icon(secili.id == s.id ? Icons.check : null),
                title: Text(_izAdi(s.title, s.language, s.id)),
                onTap: () {
                  _p.setAudioTrack(s);
                  Navigator.pop(c);
                },
              ),
          ]),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ust = [
      MaterialCustomButton(icon: const Icon(Icons.arrow_back), onPressed: () => Navigator.pop(context)),
      const SizedBox(width: 6),
      Expanded(
        child: Text(widget.baslik,
            maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(color: Colors.white, fontSize: 15)),
      ),
      if (_asilBoy > 480)
        TextButton(
          onPressed: _boyMenusu,
          style: TextButton.styleFrom(foregroundColor: Colors.white, minimumSize: const Size(48, 48)),
          child: Text(_boyBekle != 0 ? '${_boyAdi(_boyBekle)}…' : _boyAdi(_boy == 0 ? _asilBoy : _boy),
              style: const TextStyle(fontWeight: FontWeight.w700)),
        ),
      if (widget.sesUrl == null) MaterialCustomButton(icon: const Icon(Icons.audiotrack), onPressed: _sesMenusu),
      if (widget.sesUrl == null || widget.gecAltyazi != null)
        MaterialCustomButton(icon: const Icon(Icons.subtitles), onPressed: _altyaziMenusu),
    ];
    final alt = [
      const MaterialPlayOrPauseButton(),
      const MaterialPositionIndicator(),
      const Spacer(),
      // dizi: önceki / sonraki bölüm ve bölüm seçici (sağ altta)
      if (_onceki != null)
        MaterialCustomButton(
          icon: const Icon(Icons.skip_previous),
          onPressed: () => _bolumeGec(_onceki!),
        ),
      if (_sonraki != null)
        MaterialCustomButton(
          icon: const Icon(Icons.skip_next),
          onPressed: () => _bolumeGec(_sonraki!),
        ),
      if (_bolumler.isNotEmpty)
        TextButton.icon(
          onPressed: _bolumMenusu,
          style: TextButton.styleFrom(foregroundColor: Colors.white),
          icon: const Icon(Icons.video_library_outlined, size: 20),
          label: const Text('Bölümler'),
        ),
    ];
    // Yatay tam ekranda kamera çentiği ve yuvarlak köşeler düğmeleri
    // kesmesin: kenarlardan güvenli alan kadar (en az 24) içeride dur.
    final kenar = MediaQuery.viewPaddingOf(context);
    final sol = kenar.left < 24 ? 24.0 : kenar.left + 8;
    final sag = kenar.right < 24 ? 24.0 : kenar.right + 8;
    final altBosluk = kenar.bottom < 12 ? 12.0 : kenar.bottom + 4;
    final tema = MaterialVideoControlsThemeData(
      topButtonBar: ust,
      bottomButtonBar: alt,
      seekOnDoubleTap: true,
      seekBarPositionColor: R.metin,
      seekBarThumbColor: R.metin,
      buttonBarButtonColor: Colors.white,
      buttonBarButtonSize: 28,
      buttonBarHeight: 60,
      backdropColor: const Color(0x99000000),
      topButtonBarMargin: EdgeInsets.fromLTRB(sol, 8, sag, 0),
      bottomButtonBarMargin: EdgeInsets.fromLTRB(sol, 0, sag, altBosluk),
      seekBarMargin: EdgeInsets.fromLTRB(sol, 0, sag, 0),
      seekBarHeight: 3.5,
      seekBarThumbSize: 14,
    );
    return Scaffold(
      backgroundColor: Colors.black,
      // Listener jest yarışına girmez: oynatıcı denetimlerinin dokunma,
      // çift dokunma ve kaydırma hareketleri olduğu gibi çalışır.
      body: Listener(
        onPointerDown: _parmakIndi,
        onPointerMove: _parmakOynadi,
        onPointerUp: _parmakKalkti,
        onPointerCancel: _parmakKalkti,
        child: Stack(children: [
        MaterialVideoControlsTheme(
          normal: tema,
          fullscreen: tema,
          child: Video(
            key: _videoKey,
            controller: _vc,
            fit: _secilenSigdirma,
            controls: MaterialVideoControls,
            subtitleViewConfiguration: _altyaziGorunumu(),
          ),
        ),
        if (_sigdirmaYazisi != null)
          IgnorePointer(
            child: Center(
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 10),
                decoration: BoxDecoration(color: Colors.black54, borderRadius: BorderRadius.circular(20)),
                child: Text(_sigdirmaYazisi!, style: const TextStyle(color: Colors.white, fontSize: 15)),
              ),
            ),
          ),
        if (_geriSayim != null && _sonraki != null)
          Positioned(right: 24, bottom: 90, child: _sonrakiKarti(_sonraki!))
        else if (_atlanacak != null)
          Positioned(
            right: 24,
            bottom: 90,
            child: FilledButton(
              onPressed: () {
                final g = _atlanacak!;
                _p.seek(Duration(milliseconds: (g.son * 1000).round()));
                setState(() => _atlanacak = null);
              },
              child: Text(_atlaYazisi(_atlanacak!.tur)),
            ),
          ),
      ]),
      ),
    );
  }

  Widget _sonrakiKarti(Bolum b) => Container(
        width: 320,
        padding: const EdgeInsets.fromLTRB(16, 14, 16, 14),
        decoration: BoxDecoration(
          color: const Color(0xE61C1A18),
          borderRadius: BorderRadius.circular(14),
          border: Border.all(color: Colors.white24),
        ),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
          Text('Sonraki bölüm · $_geriSayim sn', style: const TextStyle(color: R.soluk, fontSize: 12.5)),
          const SizedBox(height: 4),
          Text('S${b.sezon} · B${b.no}  ${b.baslik.isEmpty ? 'Bölüm ${b.no}' : b.baslik}',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(color: Colors.white, fontSize: 15, fontWeight: FontWeight.w700)),
          const SizedBox(height: 12),
          Row(children: [
            Expanded(
              child: FilledButton.icon(
                onPressed: () => _bolumeGec(b),
                icon: const Icon(Icons.play_arrow, size: 20),
                label: const Text('Şimdi oynat'),
              ),
            ),
            const SizedBox(width: 8),
            OutlinedButton(onPressed: _sayaciIptal, child: const Text('İptal')),
          ]),
        ]),
      );

  String _atlaYazisi(String tur) => switch (tur) {
        'op' => 'İntroyu geç',
        'ed' => 'Jeneriği geç',
        'recap' => 'Özeti geç',
        _ => 'Geç',
      };
}

class _AltBaslik extends StatelessWidget {
  final String yazi;
  const _AltBaslik(this.yazi);
  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
        child: Text(yazi, style: const TextStyle(color: R.silik, fontSize: 12.5)),
      );
}
