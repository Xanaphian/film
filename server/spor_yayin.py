"""Spor yayınları: canlı maçın ve eski maçların RESMİ, ücretsiz yayınını bulur.

  POST /api/spor/yayin     bir maç için oynatılabilir yayınlar
  GET  /api/spor/kanallar  şu an açık ücretsiz spor kanalları ve oynayan program
  GET  /api/spor/arsiv     bir takımın resmi kanallardaki maçları (tam maç önce)

Kaynaklar yalnız yayın hakkı sahipleri: TRT'nin kendi canlı yayın adresleri ve
aşağıdaki resmi YouTube kanalları (kanal kimliğiyle; ada bakılmaz, taklit kanallar
elenir). Abonelikli yayınların (beIN, S Sport Plus) görüntüsü buradan verilmez;
uygulama o maçlarda yayıncının sayfasını açar.
"""

from __future__ import annotations

import html
import logging
import re
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from typing import Callable

import httpx
from fastapi import APIRouter, Depends, HTTPException
from pydantic import BaseModel, Field

import youtube

log = logging.getLogger("naphian.spor")

# Resmi YouTube kanalları: kimlik → (ad, sporlar)
KANALLAR = {
    "UCPe9vNjHF1kEExT5kHwc7aw": ("beIN SPORTS Türkiye", {"futbol", "f1"}),
    "UCNopxUNUMinlK3ybMGlpbGQ": ("beIN SPORTS Arşiv", {"futbol"}),
    "UCfYNqluOf8EbQkL44otydMw": ("TRT SPOR", {"futbol", "basketbol", "voleybol"}),
    "UCebdo7-2NdjcktKzco64iNw": ("TRT SPOR Yıldız", {"futbol", "basketbol", "voleybol"}),
    "UCJElRTCNEmLemgirqvsW63Q": ("A Spor", {"futbol"}),
    "UCUVZ7T_kwkxDOGFcDlFI-hg": ("atv", {"futbol"}),
    "UCVoNfzLtczc_TV8-xKjcmKg": ("Türkiye Futbol Federasyonu", {"futbol"}),
    "UCQpeujIamj2ZOKXZnrxTRhA": ("Galatasaray", {"futbol"}),
    "UCpdSUUHlxMjO0c5824FGcsA": ("S Sport", {"basketbol", "voleybol", "ufc"}),
    "UCGr3nR_XH9r6E5b09ZJAT9w": ("EuroLeague", {"basketbol"}),
    "UC8XRC858pOERvclUDb_d7rg": ("European Volleyball", {"voleybol"}),
    "UCNMg6XDhRZI2QzL4pWOvP_w": ("Volleyball World", {"voleybol"}),
    "UCTgQ8Bfq3AUuo1vWULdvRKw": ("TVF Voleybol TV", {"voleybol"}),
    "UCvgfXK4nTYKudb0rFR6noLA": ("UFC", {"ufc"}),
    "UCsPI6vY0Wl4nGqIV6X0080g": ("S Sport'ta UFC", {"ufc"}),
    "UCB_qr75-ydFVKSF9Dmo6izg": ("FORMULA 1", {"f1"}),
}
SPORLAR = "^(futbol|basketbol|voleybol|ufc|f1)$"

# TRT'nin herkese açık canlı yayınları: akıştaki adı → (görünen ad, adres)
TRT = {
    "trt spor": ("TRT Spor", "https://tv-trtspor1.medya.trt.com.tr/master.m3u8"),
    "trt spor yildiz": ("TRT Spor Yıldız", "https://tv-trtspor2.medya.trt.com.tr/master.m3u8"),
    "trt 1": ("TRT 1", "https://tv-trt1.medya.trt.com.tr/master.m3u8"),
}
TRT_AKIS = "https://www.trt.net.tr/yayin-akisi"

TAM = ("macin tamami", "full mac", "full match", "full fight", "full game", "full race", "tam mac", "tek parca")
OZET = ("ozet", "highlights", "en iyi anlar")
# yayın değil sohbet, simülasyon ya da kısa kesit olanlar
KOTU = ("efootball", "simulasyon", "simulation", "fifa 2", "ea fc", "pes 20", "reaction", "mac sonu", "mac onu", "orta nokta",
        "basin toplanti", "press conference", "antrenman", "tahmin", "preview", "weigh in", "radio rewind", "drivers react",
        "fastest lap", "soyunma odasi", "marathon", "embedded", "countdown", "studyo")
GENEL = {"fc", "fk", "sk", "sc", "cf", "ac", "as", "afc", "cp", "bk", "spor", "club", "kulubu", "united", "city", "real", "istanbul",
         "women", "kadin", "erkek", "the", "de", "and", "ve", "belediyespor", "belediyesi", "bld", "saint", "beko", "vs"}
EK_ADLAR = {
    "paris saint germain": ["psg"], "marseille": ["marsilya"], "aek athens": ["aek"], "bayern munich": ["bayern", "munih"],
    "red star belgrade": ["kizilyildiz"], "olympiacos": ["olympiakos"], "atletico madrid": ["atletico"],
    "internazionale": ["inter"], "fenerbahce tarfin": ["fenerbahce"], "usa": ["abd"], "abd": ["usa", "united states"],
}

_kilit = threading.Lock()
_bellek: dict[str, tuple[float, object]] = {}


def norm(s: str) -> str:
    s = s.replace("İ", "i").replace("I", "i").lower()
    s = s.translate(str.maketrans("ığüşöçâîûéèáíóúñãäø", "igusocaiueeaiounaao"))
    return " ".join(re.sub(r"[^a-z0-9]+", " ", s).split())


def _sakla(anahtar: str, sn: float, uret: Callable[[], object]):
    """Kısa süreli bellek. Üretim hata verirse eldeki eski değer kullanılır."""
    with _kilit:
        h = _bellek.get(anahtar)
    if h and h[0] > time.time():
        return h[1]
    try:
        d = uret()
    except Exception as e:  # noqa: BLE001 (yt-dlp ve ağ hataları çok çeşitli)
        log.warning("%s: %s", anahtar[:80], e)
        if h:
            return h[1]
        raise
    with _kilit:
        if len(_bellek) > 3000:
            _bellek.clear()
        _bellek[anahtar] = (time.time() + sn, d)
    return d


# ------------------------------------------------------------------- YouTube


def _ytara(q: str, n: int = 12, canli: bool = False) -> list[dict]:
    from yt_dlp import YoutubeDL

    ayar = youtube._ydl_ayar(extract_flat="in_playlist", extractor_args={"youtubetab": {"approximate_date": [""]}})
    if canli:
        # yalnız şu an canlı olanlar (YouTube'un kendi süzgeci)
        from urllib.parse import quote_plus

        adres = f"https://www.youtube.com/results?search_query={quote_plus(q)}&sp=EgJAAQ%253D%253D"
        ayar["playlistend"] = n
    else:
        adres = f"ytsearch{n}:{q}"
    with YoutubeDL(ayar) as ydl:
        info = ydl.extract_info(adres, download=False) or {}
    return [e for e in (info.get("entries") or []) if e and e.get("id")]


def resmi(e: dict, spor: str) -> bool:
    k = KANALLAR.get(e.get("channel_id") or "")
    return bool(k and spor in k[1])


def ad_gecer(baslik: str, adlar: list[str]) -> bool:
    """Takımın adlarından (Türkçe / orijinal) biri başlıkta geçiyor mu."""
    b = f" {norm(baslik)} "
    for ham in adlar:
        a = norm(ham)
        if not a:
            continue
        if f" {a} " in b or any(f" {x} " in b for x in EK_ADLAR.get(a, [])):
            return True
        parcalar = [p for p in a.split() if len(p) >= 3 and p not in GENEL]
        if any(f" {p} " in b for p in parcalar):
            return True
    return False


def skor_uyar(baslik: str, skor: tuple[str, str] | None) -> bool:
    """Başlıkta skor yazıyorsa maçın skoruyla aynı mı (geçen sezonun maçını eler)."""
    if not skor or not all(s and s.isdigit() for s in skor):
        return True
    m = re.search(r"(?<![\d/.\-])(\d{1,3})\s*[-–]\s*(\d{1,3})(?![\d/.\-])", baslik)
    return not m or {(m[1], m[2]), (m[2], m[1])} & {(skor[0], skor[1])} != set()


def tarih_uyar(e: dict, baslama: int, gec: int = 4) -> bool:
    """YouTube araması tarihi kabaca verir ("3 hafta önce"): yaşına göre pay bırakılır."""
    ts = e.get("timestamp")
    if not ts:
        return False
    gun = 86400
    yas = time.time() - baslama
    pay = 2 if yas < 8 * gun else 8 if yas < 35 * gun else 32 if yas < 366 * gun else 367
    return baslama - 1.5 * gun <= ts <= baslama + (gec + pay) * gun


def tur(e: dict, spor: str) -> str | None:
    b, sn = f" {norm(e.get('title') or '')} ", e.get("duration") or 0
    if any(f" {k}" in b for k in KOTU):
        return None
    if any(k in b for k in TAM) and "highlights" not in b and sn >= (180 if spor == "ufc" else 1200):
        return "tam"
    # bu kanal tam dövüşü kimi zaman yalnız "A - B | UFC 333" başlığıyla koyar
    if spor == "ufc" and e.get("channel_id") == "UCsPI6vY0Wl4nGqIV6X0080g" and " - " in (e.get("title") or "") and sn >= 600:
        return "tam"
    if any(k in b for k in OZET) and sn >= 60:
        return "ozet"
    return None


def cinsiyet_uyar(baslik: str, lig: str) -> bool:
    b, lg = f" {norm(baslik)} ", norm(lig)
    if re.search(r" u ?(1[5-9]|2[0-3]) ", b):
        return False
    if not lg.startswith(("voleybol", "basketbol")):
        return True
    kadin_b = any(f" {k}" in b for k in ("kadin", "women", "sultanlar"))
    erkek_b = any(f" {k}" in b for k in ("erkek", "men ", "efeler", "mens "))
    return not (erkek_b if "kadin" in lg else kadin_b)


def sezon_uyar(baslik: str, baslama: int) -> bool | None:
    """Başlıkta yazan sezon/yıl maçınkiyle aynı mı; hiç yazmıyorsa None."""
    t = time.gmtime(baslama)
    ilk = t.tm_year if t.tm_mon >= 7 else t.tm_year - 1
    m = re.search(r"(20\d\d)\s*[/–-]\s*(20)?(\d\d)(?!\d)", baslik)
    if m and int(m[3]) == (int(m[1]) + 1) % 100:
        return int(m[1]) == ilk
    yillar = {int(y) for y in re.findall(r"(?<!\d)(20[12]\d)(?!\d)", baslik)}
    return bool(yillar & {t.tm_year, ilk, ilk + 1}) if yillar else None


BASKA_SPOR = {
    "futbol": ("voleybol", "volley", "cev ", "basketbol", "basketball", "fiba", "euroleague", "hentbol", "futsal", "kadin"),
    "basketbol": ("voleybol", "volley", "cev ", "futbol", "super lig ", "hentbol"),
    "voleybol": ("basketbol", "basketball", "fiba", "euroleague", "futbol", "super lig ", "hentbol"),
}


def baska_spor(baslik: str, spor: str) -> bool:
    b = f" {norm(baslik)} "
    return any(f" {k}" in b or (len(k) > 6 and k in b) for k in BASKA_SPOR.get(spor, ()))


def yuklenme(video: str) -> int | None:
    """Videonun kesin yüklenme zamanı (arama yalnız "2 ay önce" der)."""
    from yt_dlp import YoutubeDL

    try:
        with YoutubeDL(youtube._ydl_ayar(ignore_no_formats_error=True)) as ydl:
            i = ydl.extract_info(f"https://www.youtube.com/watch?v={video}", download=False) or {}
        if i.get("timestamp"):
            return int(i["timestamp"])
        import calendar

        return calendar.timegm(time.strptime(i["upload_date"], "%Y%m%d"))
    except Exception as e:  # noqa: BLE001
        log.warning("yüklenme %s: %s", video, e)
        return None


class YayinIn(BaseModel):
    spor: str = Field(pattern=SPORLAR)
    lig: str = Field(default="", max_length=120)
    ev: list[str] = Field(min_length=1, max_length=4)
    dep: list[str] = Field(min_length=1, max_length=4)
    baslama: int
    canli: bool = False
    skor: tuple[str, str] | None = None


def _video(e: dict, t: str) -> dict:
    return {"tur": t, "ad": e.get("title") or "", "kanal": KANALLAR[e["channel_id"]][0], "yt": e["id"],
            "sure": int(e.get("duration") or 0)}


def eski_bul(m: YayinIn) -> list[dict]:
    ev, dep, yil = m.ev[0], m.dep[0], time.gmtime(m.baslama).tm_year
    if m.spor == "f1":
        gp, bolum = m.ev[-1], m.dep[-1]
        sorgular = [f"{bolum} Highlights {yil} {gp}", f"{yil} {gp} {bolum} FORMULA 1"]
    elif m.spor == "ufc":
        sorgular = [f"{ev} - {dep} UFC türkçe maçın tamamı", f"{ev} vs {dep} UFC full fight", f"{ev} {dep} UFC highlights"]
    elif m.spor == "voleybol":
        sorgular = [f"{ev} - {dep} maçın tamamı voleybol", f"{m.ev[-1]} vs {m.dep[-1]} full match volleyball"]
    else:
        sorgular = [f"{ev} - {dep} maç özeti {m.lig}", f"{ev} {dep} {yil} maçın tamamı"]
        if m.ev[-1] != ev or m.dep[-1] != dep:
            sorgular.append(f"{m.ev[-1]} vs {m.dep[-1]} {yil} highlights")
    with ThreadPoolExecutor(3) as h:
        listeler = list(h.map(lambda q: _guvenli(q), sorgular))
    if all(x is None for x in listeler):
        raise RuntimeError("YouTube araması yanıt vermedi")
    gorulen, bulunan = set(), []
    for e in (e for liste in listeler for e in liste or []):
        b = e.get("title") or ""
        if e["id"] in gorulen or not resmi(e, m.spor) or e.get("live_status") in ("is_live", "is_upcoming"):
            continue
        gorulen.add(e["id"])
        if m.spor == "f1":
            nb = norm(b)
            gp, bolum = norm(m.ev[-1]).replace(" grand prix", ""), norm(m.dep[-1])
            sprint = "sprint" in nb
            if gp not in nb or str(yil) not in nb or sprint != ("sprint" in bolum):
                continue
            if ("qualifying" in nb) != ("qualifying" in bolum) or any(x in nb for x in ("practice", "fp1", "fp2", "fp3", "f2 ", "f3 ")):
                continue
        elif not (ad_gecer(b, m.ev) and ad_gecer(b, m.dep)) or not skor_uyar(b, m.skor) or not cinsiyet_uyar(b, m.lig):
            continue
        elif baska_spor(b, m.spor) or sezon_uyar(b, m.baslama) is False:
            continue
        t = tur(e, m.spor)
        if not t or not tarih_uyar(e, m.baslama, 90 if m.spor == "ufc" else 4):
            continue
        bulunan.append(_video(e, t) | {"_belirsiz": m.spor != "f1" and sezon_uyar(b, m.baslama) is None})
    # başlığında sezon yazmayan video eski bir maç olabilir: kesin tarihine bakılır
    supheli = [x for x in bulunan if x.pop("_belirsiz") and time.time() - m.baslama > 8 * 86400][:5]
    if supheli:
        with ThreadPoolExecutor(5) as h:
            for x, ts in zip(supheli, h.map(lambda x: yuklenme(x["yt"]), supheli)):
                # UFC tam dövüşleri haftalar sonra yayınlar
                son = m.baslama + (90 if m.spor == "ufc" else 12) * 86400
                if ts is None or not m.baslama - 86400 <= ts <= son:
                    bulunan.remove(x)
    # tam maç önce; aynı türde Türkçe kanal ve daha uzun olan
    bulunan.sort(key=lambda x: (x["tur"] != "tam", x["kanal"] in ("UFC", "EuroLeague", "European Volleyball", "Volleyball World"), -x["sure"]))
    return bulunan[:6]


def _guvenli(q: str, canli: bool = False) -> list[dict] | None:
    try:
        return _ytara(q, 12, canli)
    except Exception as e:  # noqa: BLE001
        log.warning("youtube '%s': %s", q[:60], e)
        return None


# ------------------------------------------------------------- TRT yayın akışı


def akis_oku(sayfa: str) -> dict[str, list[tuple[int, str]]]:
    """Yayın akışı sayfası → {kanal: [(dakika, program)]}. Dakika günün başından
    sayılır; gece yarısından sonraki programlar 24 saat eklenerek sıralı kalır."""
    out: dict[str, list[tuple[int, str]]] = {}
    bloklar = re.split(r"<h2[^>]*class=\"card-texts\"[^>]*>", sayfa)[1:]
    for b in bloklar:
        bas = norm(re.sub(r"<[^>]+>", " ", html.unescape(b.split("</h2>", 1)[0])))
        kanal = bas.removesuffix(" yayin akisi")
        if kanal == bas or kanal in out:  # aynı liste dar ekranlar için yinelenir
            continue
        liste, ek, onceki = [], 0, -1
        for s, d, ad in re.findall(
            r"livestream-time\"[^>]*>\s*(\d{1,2})[.:](\d{2})\s*</span>\s*<span[^>]*livestream-title\"[^>]*>(.*?)</span>", b, re.S
        ):
            dk = int(s) * 60 + int(d)
            if dk < onceki:
                ek += 1440
            onceki = dk
            liste.append((dk + ek, " ".join(html.unescape(re.sub(r"<[^>]+>", "", ad)).split())))
        if liste:
            out[kanal] = liste
    return out


def _trt_akis() -> dict[str, list[tuple[int, str]]]:
    def al():
        r = httpx.get(TRT_AKIS, timeout=20, follow_redirects=True, headers={"User-Agent": "Mozilla/5.0"})
        r.raise_for_status()
        a = akis_oku(r.text)
        if not a:
            raise RuntimeError("TRT yayın akışı okunamadı")
        return a

    try:
        return _sakla("trt-akis", 600, al)  # type: ignore[return-value]
    except Exception:  # noqa: BLE001
        return {}


def _dakika(ts: float) -> int:
    """Türkiye saatiyle günün dakikası; TRT günü 06:00'da başlar."""
    dk = int((ts + 3 * 3600) % 86400 // 60)
    return dk + 1440 if dk < 360 else dk


def trt_bul(m: YayinIn) -> list[dict]:
    # akış yalnız bugünü gösterir
    if abs(time.time() - m.baslama) > 5 * 3600:
        return []
    dk, out = _dakika(m.baslama), []
    for k, liste in _trt_akis().items():
        for an, ad in liste:
            # tekrar yayınları başka saatte: maç saatinin yakınında başlayan program
            if -50 <= an - dk <= 20 and ad_gecer(ad, m.ev) and ad_gecer(ad, m.dep):
                if k in TRT:
                    out.append({"tur": "canli", "ad": ad, "kanal": TRT[k][0], "url": TRT[k][1]})
                elif k == "tabii spor":
                    out.append({"tur": "sayfa", "ad": ad, "kanal": "tabii Spor", "url": "https://www.tabii.com/tr/watch/live/tabiispor"})
                break
    return out


def canli_bul(m: YayinIn) -> list[dict]:
    out = trt_bul(m)
    if m.spor == "f1":
        return out
    for e in _guvenli(f"{m.ev[0]} {m.dep[0]}", canli=True) or []:
        b = e.get("title") or ""
        if e.get("live_status") == "is_live" and resmi(e, m.spor) and ad_gecer(b, m.ev) and ad_gecer(b, m.dep) \
                and cinsiyet_uyar(b, m.lig) and not baska_spor(b, m.spor) and not any(f" {k}" in f" {norm(b)} " for k in KOTU):
            out.append(_video(e, "canli"))
    out.sort(key=lambda x: x["tur"] == "sayfa")
    return out


# ------------------------------------------------------------------- kanallar

YT_KANAL = (("UCJElRTCNEmLemgirqvsW63Q", "A Spor", "A Spor canlı yayın"),
            ("UCPe9vNjHF1kEExT5kHwc7aw", "beIN SPORTS HABER", "beIN SPORTS HABER canlı yayın"))


def kanal_listesi() -> list[dict]:
    akis, simdi, out = _trt_akis(), _dakika(time.time()), []
    for k, (ad, url) in TRT.items():
        prog = ""
        for an, p in akis.get(k, []):
            if an <= simdi:
                prog = p
        out.append({"tur": "canli", "kanal": ad, "ad": prog, "url": url})
    for kimlik, ad, q in YT_KANAL:
        for e in _guvenli(q, canli=True) or []:
            if e.get("channel_id") == kimlik and e.get("live_status") == "is_live":
                out.append({"tur": "canli", "kanal": ad, "ad": "", "yt": e["id"]})
                break
    return out


def arsiv_bul(takim: str, spor: str) -> list[dict]:
    sorgular = {
        "ufc": ["S Sport'ta UFC türkçe maçın tamamı", "UFC full fight", "UFC full fight title 2026", "UFC free fight"],
        "f1": ["FORMULA 1 race highlights", "Formula 1 full race", "FORMULA 1 qualifying highlights"],
    }.get(spor) or [f"{takim} maçın tamamı {spor}", f"{takim} full match {spor}", f"{takim} maç özeti {spor}"]
    lig = f"{spor} kadın" if any(x in norm(takim) for x in ("kadin", "medicana", "vakifbank", "eczacibasi", "daikin")) else spor
    with ThreadPoolExecutor(3) as h:
        listeler = list(h.map(lambda q: _guvenli_n(q, 20), sorgular))
    if all(x is None for x in listeler):
        raise RuntimeError("YouTube araması yanıt vermedi")
    gorulen, out = set(), []
    for e in (e for liste in listeler for e in liste or []):
        b = e.get("title") or ""
        if e["id"] in gorulen or not resmi(e, spor) or e.get("live_status") in ("is_live", "is_upcoming"):
            continue
        gorulen.add(e["id"])
        t = tur(e, spor)
        if not t or (spor not in ("ufc", "f1") and not (ad_gecer(b, [takim]) and cinsiyet_uyar(b, lig) and not baska_spor(b, spor))):
            continue
        out.append({**_video(e, t), "an": int(e.get("timestamp") or 0)})
    out.sort(key=lambda x: (x["tur"] != "tam", -x["an"]))
    return out


def _guvenli_n(q: str, n: int) -> list[dict] | None:
    try:
        return _ytara(q, n)
    except Exception as e:  # noqa: BLE001
        log.warning("youtube '%s': %s", q[:60], e)
        return None


def make_router(current_account: Callable[..., int]) -> APIRouter:
    r = APIRouter()

    @r.post("/api/spor/yayin")
    def yayin(m: YayinIn, acc: int = Depends(current_account)):
        anahtar = f"yayin|{m.canli}|{m.spor}|{m.ev[0]}|{m.dep[0]}|{m.baslama}"
        with _kilit:
            h = _bellek.get(anahtar)
        if h and h[0] > time.time():
            return {"kaynaklar": h[1]}
        youtube._kota(acc, "spor", 400)
        try:
            bulunan = canli_bul(m) if m.canli else eski_bul(m)
        except Exception as e:  # noqa: BLE001
            log.warning("spor yayın: %s", e)
            raise HTTPException(502, "Yayın aranamadı, birazdan tekrar dene")
        # özet maçtan saatler sonra gelir: bulunamayan kısa süre saklanır
        sn = 60 if m.canli else 12 * 3600 if any(b["tur"] == "tam" for b in bulunan) else 1800 if bulunan else 600
        with _kilit:
            _bellek[anahtar] = (time.time() + sn, bulunan)
        return {"kaynaklar": bulunan}

    @r.get("/api/spor/kanallar")
    def kanallar(acc: int = Depends(current_account)):
        return {"kanallar": _sakla("kanallar", 120, kanal_listesi)}

    @r.get("/api/spor/arsiv")
    def arsiv(takim: str, spor: str, acc: int = Depends(current_account)):
        takim = takim.strip()[:60]
        if not re.match(SPORLAR, spor) or not takim:
            raise HTTPException(400, "Geçersiz istek")
        anahtar = f"arsiv|{spor}|{norm(takim)}"
        with _kilit:
            var = anahtar in _bellek and _bellek[anahtar][0] > time.time()
        if not var:
            youtube._kota(acc, "spor", 400)
        try:
            return {"videolar": _sakla(anahtar, 3600, lambda: arsiv_bul(takim, spor))}
        except Exception:  # noqa: BLE001
            raise HTTPException(502, "Maç arşivi alınamadı, birazdan tekrar dene")

    return r
