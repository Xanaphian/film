"""Resmî Türkçe dublaj: hak sahiplerinin Türkçe YouTube kanallarındaki tam bölüm ve filmler.

  GET /api/dublaj/resmi?id=tt2580046&ad=...&ad_tr=...&dizi=1&yil=2015&sezon=1&bolum=3
      → { "videolar": [{id, ad, kanal, sure, sezon, bolum, bu, uzun, kart}], "toplam": n, "eslesti": bool }
        `uzun`: birkaç bölümün arka arkaya olduğu video (listenin sonunda)
        `kart`: [sezon, bölüm], katalogdaki karşılığı; bulunamadıysa null (dublaj_esle.py)
        `eslesti`: false ise karşılıklar arkada aranıyor, birkaç saniye sonra yeniden sorulur
  GET /api/dublaj/yapimlar?dizi=1 → { "yapimlar": [katalog önizlemesi + adet] }

Yalnız dublaj_dizin.KANALLAR'daki resmî kanallara bakılır; kullanıcıların yüklediği
kopyalar hiç aranmaz. Kanalların video listesi diskte tutulur, arka planda tazelenir
(ilk alış uzun sürer, sonrakiler yalnız yeni videoları sorar). Listelerden bellekte
yalnız hazır dizin (yapım → videolar) durur. Oynatma youtube.py'nin
/api/youtube/hazirla ucundan olur.

Türkçe altyazılı Çin dizileri (altyazili.py) de aynı uçlardan gelir; videolarında
"altyazili" yazar ve kendi satırlarında ("AltyaziAsya") dururlar.

Kataloğa da karışır (app.py): "mucize" gibi Türkçe adla arama ve ana sayfadaki
"Türkçe dublaj" satırı bu dizinden gelir.
"""

from __future__ import annotations

import difflib
import functools
import json
import logging
import os
import re
import statistics
import threading
import time
import unicodedata
from collections import Counter, defaultdict
from itertools import zip_longest
from pathlib import Path
from typing import Callable

from fastapi import APIRouter, Depends

import altyazili
import dublaj_esle
from dublaj_dizin import AFISSIZ, ASYA, FILMLER, KANALLAR, OZEL, SIRASI_AYNI, SIRASI_FARKLI, SURUMLU, YAPIMLAR, Yapim

log = logging.getLogger("naphian.dublaj")

# Hiçbir zaman bölüm sayılmayanlar: canlı tekrar, sahne, müzik, tanıtım…
ASLA = re.compile(
    r"\b(canli|live|sahne\w*|compil\w*|best of|moments|scenes|fragman\w*|trailer|teaser|tanitim\w*|yakinda|klip\w*|sarki\w*|muzik\w*|music|song\w*|"
    r"karaoke|remix\w*|vlog\w*|diy|nasil yapilir|nasil cizilir|boyama\w*|boyayalim|oyuncak\w*|oyun\w* oyna\w*|gameplay|top 10|ilk 10|english|ingilizce|altyazili?|"
    r"tepki\w*|reaction|shorts|efsane maclar|ozet\w*|kamera arkasi|fan yapimi|neler olmustu|ilk ve son|sirlari acikliyor|minutes of|alfabe\w*|abc)\b"
)
# Birden çok bölümün derlemesi: tek bölüm değildir ama izlenebilir ("uzun")
DERLEME = re.compile(
    r"\b(derleme\w*|delerme|marat\w+|en iyi\w*|en komik\w*|en sevimli\w*|en tatli\w*|en duygusal\w*|en buyulu\w*|anlar\w*|anlari|collection|koleksiyon\w*|"
    r"dakika uzunlugunda|\d+ dakika\w*|\d+ dk|\d+ saat\w*|\d+ sa|tum bolumler\w*|tum \d+ bolum|full episodes?|paket \d+|bolum koleksiyonu|bolum birden|\d+ bolum bir arada|bolumler)\b"
)
# Derlemelerden de izlenecek yanı olmayanlar
ANLAR = re.compile(r"\b(en iyi anlar\w*|anlar\w*|anlari|en komik\w*|en iyi \d+)\b")
TAM = re.compile(r"\b(tam|tum|full) bolum\w*\b")
DUBLAJ = re.compile(r"\b((turkce|tr) dublaj\w*|turkish dub\w*)\b")
ONEMSIZ = re.compile(
    r"^(tam bolum\w*|tum bolum|(tv de )?(tam |tum )?(turkce |yeni )*bolum\w*( izle)?( hd)?|tam film|turkce tam film|yeni bolum\w*|yeni bolumleri hd|yeni full bolum\w*( izle)?|full bolum\w*( izle)?|yeni|yeni sezon|yeni icerik|full|turkce dublajli|bolum|nostaljik tam bolum|"
    r"tv den once youtube\W?(da|ta)|turkce dublaj\w*|turkce|hd|ilk sezon|kisa versiyon|4k versiyon( kanal ?7)?|dublaj ve orijinal dil secenekli|4k|uzun bolum|tek parca|"
    r"cizgi filmler?|cizgi film izle|animasyon|(cocuklar|bebekler) icin (komik )?(cizgi film\w*|karikaturler)|cizgi filmleri cocuklar icin|cocuklara ozel|turk cocuk cizgi filmleri|"
    r"simdi spacetoon tv de|full bolum izle|sezon \d+|\d+ sezon|programinin en iyi bolumleri|.* turkce resmi kanal|.* resmi kanal|"
    r"cartoon network\w*( turkiye)?|cartoonnetwork\w*|cartoonitoturkiye|disneyplustr|disney channel\w*( turkiye)?|disney turkiye|wildbrain \w+|wildbrain|minika\w*( \w+)?|\w*(pakistanidrama|turkdizisi)\w*|kanal ?7|"
    r"pakistan dizisi|tayland dizisi|pakistandizileri|kanal7dizileri|transformers turkce|barbie turkiye|paw patrol turkiye|masha and the bear( turkey)?)$"
)
AYIR = re.compile(r"\s*[|│•▶#]\s*|\s+[-–—Iıl]\s+|\s*\[|\]\s*|\s*@|(?<=\S)\s*\((?=\D*\d+\.? ?\w*\.? ?(?:sezon|bölüm)|\d+\.? ?(?:sezon|bölüm)|(?:sezon|bölüm) ?\d)", re.I)
# süs ve emojiler de ad ile bölümü ayırır: "🦋 İzinsiz Girmek Yasak 🐰"
SUS = re.compile("[\U0001F000-\U0001FAFF←-⇿⌀-⏿①-⓿■-➿⬀-⯿™®️​-‍]+")
# 2021'in Şirinler'i aynı kanalda, adı da aynı; yalnız başlık biçimi farklı
_SIRINLER_YENI = re.compile(r"\|\s*Şirinler\s*\|\s*Türkçe\s*$", re.I)

TAM_YENILE = 14 * 86400     # silinen videolar listeden düşsün
YENI_BAK = 12 * 3600
# başka dillerin videoları da karışabiliyor
YABANCI = re.compile("[\u0400-\u052F\u0600-\u06FF\u0900-\u097F\u3040-\u30FF\u4E00-\u9FFF\uAC00-\uD7AF]")
EN_KISA = 4 * 60            # listede tutulan en kısa video
UZUN_EN_COK = 200 * 60
FILM_EN_AZ = 55 * 60


_HARF = str.maketrans("ıİşŞğĞçÇöÖüÜâÂîÎûÛ", "iissggccoouuaaiiuu")
_HARF_DISI = re.compile(r"[^a-z0-9]+")
_AKSAN = re.compile("[\u0300-\u036f]+")


@functools.lru_cache(8192)
def sade(s: str) -> str:
    s = s.translate(_HARF).lower()
    if not s.isascii():
        s = _AKSAN.sub("", unicodedata.normalize("NFKD", s))
    return _HARF_DISI.sub(" ", s).strip()


def sezon_bolum(t: str) -> tuple[int | None, int | None]:
    """Sadeleştirilmiş başlıktan (sezon, bölüm)."""
    for d in (r"\bs0*(\d{1,2}) ?e0*(\d{1,3})\b", r"\bsezon 0*(\d{1,2}) bolum 0*(\d{1,3})\b", r"\b(\d{1,2}) ?sezon (\d{1,3}) ?bolum\b"):
        if m := re.search(d, t):
            return int(m[1]), int(m[2])
    sez = re.search(r"\b(?:sezon |mevsim |s)0*(\d{1,2})\b", t) or re.search(r"\b(\d{1,2}) ?sezon\b", t)
    bol = re.search(r"\b(\d{1,3}|1\d{3}) ?bolum\b", t) or re.search(r"\bbolum 0*(\d{1,3})\b", t) or re.search(r"\bep ?0*(\d{1,3})\b", t)
    return (int(sez[1]) if sez else None), (int(bol[1]) if bol else None)


def _parcala(baslik: str) -> list[str]:
    return [p for p in (x.strip(" -–|:!.()") for x in AYIR.split(SUS.sub(" | ", baslik)) if x) if sade(p) not in ("", "i", "l")]


_NUMARA = re.compile(r"( (s\d+ ?e\d+|sezon \d+|\d+ ?sezon|bolum \d+|\d+ ?bolum|dizisi|pakistan|tayland|hint|turkce|turkish|turk|turkiye|hd|final|yeni|ozel))+$")


def _yalin(p: str) -> str:
    """'Beyblade X 42. Bölüm' → 'beyblade x' (başlık parçasından yapım adı)"""
    return _NUMARA.sub("", " " + sade(p)).strip()


# ------------------------------------------------------------------ kesimler

# Kanal 7'nin kanalları aynı diziyi televizyon, kısa, uzun… diye birkaç kez ve her birini
# ayrı numarayla yayınlıyor, araya da binlerce sahne koyuyor. Başlığında dizinin adı ile
# numarasından başka söz bulunmayan video bölümdür; numaralar ancak aynı kesimin içinde ardışıktır.
_SURUM_SUS = frozenset(
    "hint endonezya pakistan dizi dizisi dizileri turkce dublaj bolum sezon sezonu kanal kanal7 kanal7hintdiziler k ultra hd uhd versiyon versiyonu final tek parca full tam yeni "
    "ocak subat mart nisan mayis haziran temmuz agustos eylul ekim kasim aralik "
    "pazartesi sali carsamba persembe cuma cumartesi pazar".split()
)
_SURUM_TURU = frozenset("kisa uzun tv yeniden izliyoruz ozel ramazan genisletilmis".split())
_SURUM_EN_KISA = 11 * 60


def _surum_bolumu(baslik: str) -> tuple[Yapim, tuple, int, int] | None:
    """'Masum Hint Dizisi | 405. Bölüm (Uzun Versiyon)' → (yapım, kesim, sezon, bölüm)"""
    t = re.sub(r"(\d)([a-z])", r"\1 \2", sade(re.sub(r"[#@][^\s#@]+", " ", baslik)))     # "30Haziran"
    s, b = sezon_bolum(t)
    if not b:
        return None
    t = re.sub(r"\b\d ?sezon\b|\b\d+ ?bolum\b|\bbolum \d+\b", " ", t)
    soz = t.split()
    yapim, adlar, i, kalan = None, [], 0, set()
    while i < len(soz):
        for n in range(min(len(soz) - i, _UZUN_AD), 0, -1):
            a = " ".join(soz[i:i + n])
            y = next((y for y in _AD.get(a, []) if not y.film and (yapim is None or y is yapim)), None)
            if y:
                yapim, i = y, i + n
                adlar.append(a)
                break
        else:
            kalan.add(soz[i])
            i += 1
    kalan = {k for k in kalan if k not in _SURUM_SUS and not k.isdigit()}
    if not yapim or not kalan <= _SURUM_TURU:
        return None
    return yapim, (*sorted(set(adlar)), *sorted(kalan)), s or 1, b


def _sureye_bol(bolumler: list[tuple]) -> list[list[tuple]]:
    """Başlığı aynı iki kesimi (20 dk'lık 3. bölüm, 45 dk'lık 3. bölüm) süresi ayırır."""
    no: dict[tuple, list[int]] = defaultdict(list)
    for s, b, sure, *_ in bolumler:
        no[s, b].append(sure)
    cift = [(min(x), max(x)) for x in no.values() if max(x) > 1.35 * min(x)]
    if len(cift) < 3 or len(cift) < len(no) * 0.05:
        return [bolumler]
    esik = (statistics.median(a for a, _ in cift) * statistics.median(b for _, b in cift)) ** 0.5
    iki = [x for x in bolumler if x[2] < esik], [x for x in bolumler if x[2] >= esik]
    return _sureye_bol(iki[0]) + _sureye_bol(iki[1]) if all(iki) else [bolumler]


def _surum_sec(surumler: dict[tuple, list[tuple]]) -> list[tuple]:
    """Hikâyenin en çoğunu eksiksiz veren kesim: toplam süre × numaraların doluluğu."""
    def puan(x: list[tuple]) -> float:
        tek = {(s, b): sure for s, b, sure, *_ in x}
        son: dict[int, int] = {}
        for s, b in tek:
            son[s] = max(son.get(s, 0), b)
        return sum(tek.values()) * (len(tek) / sum(son.values())) ** 2

    secilen, hepsi = max(((y, x) for x in surumler.values() for y in _sureye_bol(x)), key=lambda z: puan(z[0]))
    # süresi alışılmadık olduğu için öbür kesimden sayılan bölüm eksik kalmasın
    var, orta = {(s, b) for s, b, *_ in secilen}, statistics.median(x[2] for x in secilen)
    for x in sorted(hepsi, key=lambda x: abs(x[2] - orta)):
        if x[:2] not in var:
            var.add(x[:2])
            secilen = [*secilen, x]
    return secilen


# ------------------------------------------------------------------ dizin

_KIMLIK: dict[str, Yapim] = {y.kimlik: y for y in YAPIMLAR}
# başlıktaki ad → o adı taşıyan yapımlar (aynı adlıları süre ayırır)
_AD: dict[str, list[Yapim]] = defaultdict(list)
# istemciden ya da aramadan gelen ad → yapımlar
_GENIS_AD: dict[str, list[Yapim]] = defaultdict(list)
for _y in YAPIMLAR:
    for _a in _y.adlar:
        _AD[_a].append(_y)
    for _a in {sade(_y.ad), sade(_y.ozgun), re.sub(r" \d{4}$", "", sade(_y.ad)), *_y.adlar}:
        _GENIS_AD[_a].append(_y)
# bölüm adı sanılmayacak sözler: "Nefes - Siyani | 3. Bölüm"
_BOLUM_ADLARI = {y.kimlik: {*y.adlar, sade(y.ad), *(sade(p) for p in re.split(r"[:(]", y.ad))} - {""} for y in YAPIMLAR}
_UZUN_AD = max(len(a.split()) for a in _AD)


def _yapim_adlari(parca: list[str]) -> list[str]:
    """Parçalarda geçen bilinen yapım adları, en uzunu başta."""
    out = set()
    for p in parca:
        y = _yalin(p)
        if y in _AD:
            out.add(y)
            continue
        # "Pearlie: Rüya / Ev Gibisi Yoktur": iki noktadan önceki söz tek sözcük de olsa addır
        if ":" in p and " " not in (y := _yalin(p.split(":")[0])) and y in _AD:
            out.add(y)
            continue
        # "Peppa Pig Yeni bölümler Yetenek Günü", "Maşa İle Koca Ayı 49": ad parçanın başında.
        # Tek sözcüklü ad cümle başına da denk gelir ("Mucize gibi…"), ona bakılmaz.
        s = sade(p).split()
        for n in range(min(len(s), _UZUN_AD), 1, -1):
            a = " ".join(s[:n])
            if a in _AD:
                out.add(a)
                break
    return sorted(out, key=lambda a: (-len(a.split()), -len(a)))


def _ayikla(kanal: str, sure: int, baslik: str) -> tuple[Yapim, bool, list[str], str] | None:
    """Videonun ait olduğu bilinen yapım: (yapım, uzun mu, parçalar, sade başlık)"""
    k = KANALLAR[kanal]
    t = sade(baslik)
    if ASLA.search(t) or YABANCI.search(baslik):
        return None
    parca = _parcala(baslik)
    dk = sure / 60
    # aynı adı taşıyanlardan (eski ve yeni Vikingler Viki) kanalın kendi yapımı önce gelir
    adaylar = [y for a in _yapim_adlari(parca) for y in sorted(_AD[a], key=lambda y: y.kimlik != k.asil) if y.kimlik not in SURUMLU]
    if kanal == "UCOTtx7aofPmgcwMp8cLQKHw" and dk < 15 and _SIRINLER_YENI.search(baslik):
        adaylar = [_KIMLIK["tt14670820"]]
    if not adaylar:
        if not k.asil:
            return None
        adaylar = [_KIMLIK[k.asil]]
    elif k.asil and not any(y.kimlik == k.asil for y in adaylar):
        adaylar.append(_KIMLIK[k.asil])
    # "Pikapların En İyisi | 18. Sezon 15. Bölüm": numarası varsa bölümdür
    derleme = DERLEME.search(t) and (None in sezon_bolum(t) or re.search(r"\b(derleme|maraton|koleksiyon)", t))
    # en belirgin ad kazanır; aynı ad birden çok yapımınsa süresi uyan
    for y in adaylar:
        if y.film and dk >= y.en_az and not derleme and dk <= y.en_cok:
            return y, False, parca, t
        if not y.film and not derleme and y.en_az <= dk < y.en_cok + 1:
            return y, False, parca, t
    if sure <= UZUN_EN_COK and not ANLAR.search(t):
        for y in adaylar:
            if not y.film and dk >= max(y.en_az * 1.8, y.en_cok if not derleme else 0, 9):
                return y, True, parca, t
    return None


def _temiz(isim: str) -> str:
    isim = "".join(c for c in isim if unicodedata.category(c) not in ("So", "Sk", "Cs", "Cf", "Mn", "Co", "Cn"))
    isim = re.sub(r"\s*\(?\b((tam|yeni|full) bölüm( izle)?|4k versiyon)\b\)?", " ", isim.replace("İ", "i") if sade(isim) in ("yeni bolum izle", "tam bolum") else isim, flags=re.I)
    if isim.count("(") != isim.count(")"):
        isim = isim.replace("(", " ").replace(")", " ")
    return re.sub(r"\s+", " ", isim).strip(" -–:.,\"“”")


def _video(kanal: str, vid: str, sure: int, baslik: str, parca: list[str], t: str, adlar: set[str], uzun: bool = False) -> dict:
    s, b = sezon_bolum(t)
    if uzun:
        b = None
    elif b is None and re.search(r"\bpilot bolum\b", t):
        b = 1
    kalan = [p for p in parca if _yalin(p) and _yalin(p) not in adlar and not ONEMSIZ.match(sade(p))]
    isim = ""
    for p in kalan:
        isim = _temiz(p)
        # ad parçanın başındaysa kalanı bölüm adıdır
        for a in adlar:
            soz, n = isim.split(), len(a.split())
            if len(soz) > n and sade(" ".join(soz[:n])) == a and not soz[n][0].islower():
                isim = " ".join(soz[n:]).strip(" -–:.,")
        # "Yeni Sezon", "Bölüm 5" gibi yalnız numaradan ibaretse
        if re.fullmatch(r"(yeni|tam|tum|ozel|final|full|izle|anime|minika|go|hd|cizgi film|sezon|bolum\w*|s\d+ ?e\d+|ep ?\d+|klasik|\d+| )*", sade(isim)):
            isim = ""
        if isim:
            break
    isim = isim or (f"{b}. bölüm" if b is not None else _temiz(baslik))
    v = {"id": vid, "ad": isim, "kanal": KANALLAR[kanal].ad, "sure": sure, "sezon": s, "bolum": b, "uzun": uzun}
    if KANALLAR[kanal].cok_dilli:
        # "BÖLÜM 2: Şeker Dolu Kaos! Türkçe Dublaj" → "Şeker Dolu Kaos!"
        isim = re.sub(r"^(bölüm \d+|\d+\. bölüm):\s*|\s*türkçe dublaj$", "", isim.replace("İ", "i"), flags=re.I)
        v |= {"ad": "Pilot bölüm" if re.search(r"\bpilot( bolum)?$", sade(isim)) else isim[:1].upper().replace("I", "İ" if isim[0] == "i" else "I") + isim[1:], "cok_dilli": True}
    return v


def _tekle(videolar: list[dict]) -> list[dict]:
    """Aynı bölümün ikinci kopyaları atılır (uzun olan kalır), numara sırasına dizilir."""
    tek: dict[tuple, dict] = {}
    for v in videolar:
        k = (v["sezon"], v["bolum"]) if v["sezon"] and v["bolum"] else (v["uzun"], sade(v["ad"]), v["bolum"])
        if k not in tek or tek[k]["sure"] < v["sure"] * 0.8:
            tek[k] = v
    sirali = sorted(tek.values(), key=lambda v: (v["uzun"], v["sezon"] or 99, v["bolum"] or 999, re.sub(r"\d+", lambda m: m[0].zfill(4), sade(v["ad"]))))
    # "Maşa'nın Masalları" on beş kez görünmesin: aynı adlılar numarasıyla ayrılır
    say = Counter(sade(v["ad"]) for v in sirali if not (v["sezon"] and v["bolum"]))
    kacinci: Counter = Counter()
    for v in sirali:
        a = sade(v["ad"])
        if say[a] > 1 and not (v["sezon"] and v["bolum"]):
            kacinci[a] += 1
            if v["bolum"]:
                v["ad"] = f"{v['bolum']}. bölüm · {v['ad']}"
            elif kacinci[a] > 1:
                v["ad"] = f"{v['ad']} ({kacinci[a]})"
    bolum = [v for v in sirali if not v["uzun"]]
    # bölümleri tek tek yayınlanan yapımda derlemeye pek gerek yok
    return bolum + [v for v in sirali if v["uzun"]][: 25 if len(bolum) >= 40 else 80]


def _kart(kimlik: str, v: dict, sezonlu: bool) -> list[int] | None:
    s, b = v["sezon"] or (None if sezonlu else 1), v["bolum"]
    if v["uzun"] or not b:
        return None
    if f := SIRASI_FARKLI.get(kimlik):
        sira = f.get(s, ())
        return [s, sira[b - 1]] if b <= len(sira) and sira[b - 1] else None
    return [s, b] if s and kimlik in SIRASI_AYNI else None


class Dizin:
    """Bütün kanal listelerinden çıkarılan hazır sonuç. Kurulduktan sonra değişmez."""

    def __init__(self, satirlar, filmler: dict[str, dict] | None = None, kimlikler: dict[str, dict] | None = None):
        bilinen: dict[str, list[dict]] = defaultdict(list)
        genel: dict[str, list[tuple]] = defaultdict(list)
        surumler: dict[str, dict[tuple, list[tuple]]] = defaultdict(lambda: defaultdict(list))
        self.filmler: list[dict] = []       # {ad, adlar, yil, video}
        gorulen = set()
        for kanal, vid, sure, baslik in satirlar:
            k = KANALLAR.get(kanal)
            if not k or vid in gorulen or sure < EN_KISA or (k.haric and k.haric in baslik):
                continue
            gorulen.add(vid)
            if sure >= FILM_EN_AZ and (f := _film(kanal, vid, sure, baslik)):
                self.filmler.append(f)
                continue
            if k.film:
                continue
            if k.surum:
                if sure >= _SURUM_EN_KISA and (x := _surum_bolumu(baslik)) and x[0].en_az <= sure / 60 <= x[0].en_cok:
                    surumler[x[0].kimlik][kanal, *x[1]].append((x[2], x[3], sure, vid, k.ad))
                continue
            if vid in OZEL:     # dizinin sayfasında da (uzun olarak) kalır
                y = _KIMLIK[OZEL[vid]]
                bilinen[y.kimlik].append({"id": vid, "ad": y.ad, "kanal": k.ad, "sure": sure, "sezon": None, "bolum": None, "uzun": False})
            if y := _ayikla(kanal, sure, baslik):
                yapim, uzun, parca, t = y
                if k.cok_dilli and uzun:    # derlemelerin Türkçe sesi yok
                    continue
                if not uzun and k.kesit and sure < 18 * 60 and not TAM.search(t) and sezon_bolum(t)[1] is None:
                    continue
                bilinen[yapim.kimlik].append(_video(kanal, vid, sure, baslik, parca, t, _BOLUM_ADLARI[yapim.kimlik], uzun))
            elif 9 * 60 <= sure <= 130 * 60 and not k.asil and not k.cok_dilli:
                t = sade(baslik)
                if ASLA.search(t) or DERLEME.search(t) or (k.kesit and sure < 18 * 60 and not TAM.search(t) and sezon_bolum(t)[1] is None):
                    continue
                parca = _parcala(baslik)
                for a in {_yalin(p) for p in parca}:
                    if len(a) >= 4 and not a.isdigit() and not ONEMSIZ.match(a):
                        genel[a].append((kanal, vid, sure, baslik))
        for kimlik, x in surumler.items():
            if kimlik not in bilinen:
                sec = _surum_sec(x)
                cok = len({s for s, *_ in sec}) > 1
                bilinen[kimlik] = [{"id": vid, "ad": f"{b}. bölüm", "kanal": ad, "sure": sure, "sezon": s if cok else None, "bolum": b, "uzun": False}
                                   for s, b, sure, vid, ad in sec]
        self.bilinen: dict[str, list[dict]] = {k: _tekle(v) for k, v in bilinen.items()}
        for k in self.bilinen:
            if k in SIRASI_AYNI or k in SIRASI_FARKLI:
                sezonlu = any(v["sezon"] for v in self.bilinen[k] if not v["uzun"])
                for v in self.bilinen[k]:
                    v["kart"] = _kart(k, v, sezonlu)
        # Türkçe altyazılı diziler; dublajlısı da varsa o gösterilir
        self.altyazili: dict[str, Yapim] = {}
        for d in altyazili.DIZILER:
            b = {"id": d["kimlik"], "yil": d["yil"]} if d.get("kimlik") else (kimlikler or {}).get(d["ozgun"]) or {}
            if (k := b.get("id")) and k not in self.bilinen:
                self.altyazili[k] = Yapim(k, d["ad"], d["ozgun"], b.get("yil") or 0, (), 0, 0)
                self.bilinen[k] = altyazili.videolar(d)
        # tek tük geçen sözler dizi adı değildir
        self.genel = {a: v for a, v in genel.items() if len(v) >= 3}
        # film → katalog kimliği (Film sınıfı arka planda bulur)
        self.kimlikli: dict[str, dict] = {}
        for f in self.filmler:
            e = FILMLER.get(f["video"]["id"])
            if (b := {"id": e.kimlik, "yil": e.yil} if e else (filmler or {}).get(f["video"]["id"])) and b.get("id"):
                f["katalog"] = b
                self.kimlikli.setdefault(b["id"], f)
        # aynı film başka kanalda yalnız Türkçe adıyla da olabiliyor
        adla = defaultdict(list)
        for f in self.kimlikli.values():
            for a in f["adlar"]:
                adla[a].append(f)
        for f in self.filmler:
            if "katalog" not in f:
                # ortak söz film adı olmayabilir ("Steven Seagal"): yıl bilinmiyorsa süre de tam tutmalı
                es = next((g for a in f["adlar"] for g in adla.get(a, []) if abs(g["video"]["sure"] - f["video"]["sure"]) <= (420 if f["yil"] else 90)
                           and (not f["yil"] or abs(f["yil"] - (g["katalog"].get("yil") or 0)) <= 1)), None)
                if es:
                    f["katalog"] = es["katalog"]
        self._listeler = {d: self._liste(d) for d in (True, False)}
        self.altyazi_liste = [_onizleme(k, y.ad, y.yil, True, len(self.bilinen[k])) for k, y in self.altyazili.items()]
        self._adlar = {p["id"]: self._arama_adlari(p) for d in (*self._listeler.values(), self.altyazi_liste) for p in d}

    def yapim(self, kimlik: str) -> Yapim | None:
        return self.altyazili.get(kimlik) or _KIMLIK.get(kimlik)

    def bul(self, kimlik: str, ad: str, ad_tr: str = "", dizi: bool = True, yil: int = 0) -> list[dict]:
        if kimlik in self.bilinen and self.yapim(kimlik):
            return self.bilinen[kimlik]
        if kimlik in self.kimlikli:
            return [f["video"] for f in self.filmler if f.get("katalog", {}).get("id") == kimlik]
        adlar = [a for a in dict.fromkeys((sade(ad), sade(ad_tr))) if len(a) >= 3]
        if not dizi:
            return self._film_bul(adlar, yil, kimlik.startswith("tt"))
        if y := _yapim_bul(adlar, yil, bool(kimlik.startswith("tt"))):
            return self.bilinen.get(y.kimlik, [])
        for a in adlar:
            # tek sözcük ("Kayıp", "Nefes") başka bir dizinin adı da olabilir
            if " " in a and a in self.genel and a not in _AD:
                return _tekle([_video(*v, _parcala(v[3]), sade(v[3]), {a}) for v in self.genel[a]])
        return []

    def _film_bul(self, adlar: list[str], yil: int, kimlikli: bool) -> list[dict]:
        out = []
        for f in self.filmler:
            # kimliği bilinen film kimliğiyle bulunurdu; bu, aynı adlı başka film
            if kimlikli and "katalog" in f:
                continue
            if yil and not f["yil"] and " " not in f["adlar"][0]:
                continue
            if yil and f["yil"] and abs(f["yil"] - yil) > 1:
                continue
            if any(a == n or (len(n) > 8 and difflib.SequenceMatcher(None, a, n).ratio() >= 0.92) for a in f["adlar"] for n in adlar):
                out.append(f["video"])
        return out

    # ---- katalog

    def liste(self, dizi: bool) -> list[dict]:
        return self._listeler[dizi]

    def _liste(self, dizi: bool) -> list[dict]:
        """Katalog önizlemeleri: diziler tablodaki öne çıkanlarla, filmler yeniden eskiye."""
        if dizi:
            var = [(i, y, self.bilinen.get(y.kimlik) or []) for i, y in enumerate(YAPIMLAR) if not y.film]
            var = [(i, y, v) for i, y, v in var if len(v) >= 3]
            var.sort(key=lambda x: (x[0] if x[0] < 25 else 25, -len(x[2])))
            # yüzlerce bölümlük Hint dizileri öbürlerini geriye itmesin: biri ondan, biri bundan
            on, hint, obur = [], [], []
            for x in var:
                (on if x[0] < 25 else hint if x[1].kimlik in SURUMLU else obur).append(x)
            var = on + [x for cift in zip_longest(hint, obur) for x in cift if x]
            return [_onizleme(y.kimlik, y.ad, y.yil, True, len(v), v[0]["id"] if y.kimlik in AFISSIZ else "") for _, y, v in var]
        out = [_onizleme(y.kimlik, y.ad, y.yil, False, 1) for y in YAPIMLAR if y.film and y.kimlik in self.bilinen]
        film = [_onizleme(k, f["ad"], f["katalog"].get("yil") or f["yil"], False, 1) for k, f in self.kimlikli.items()]
        return out + sorted(film, key=lambda p: p["year"] or "", reverse=True)

    def ara(self, q: str, dizi: bool) -> list[dict]:
        """Türkçe (ya da kanaldaki) adla arama; yazım yanlışına da dayanır."""
        s = sade(q)
        if len(s) < 3:
            return []
        adaylar = self.liste(dizi) + (self.altyazi_liste if dizi else [])
        adlar = self._adlar
        sozler = s.split()

        def uyar(a: str) -> bool:
            w = a.split()
            return all(any(x.startswith(z) for x in w) for z in sozler)

        bulunan = [p for p in adaylar if any(uyar(a) for a in adlar[p["id"]])]
        if not bulunan and len(s) >= 5:
            bulunan = [p for p in adaylar if any(difflib.SequenceMatcher(None, s, a).ratio() >= 0.8 for a in adlar[p["id"]])]
        bulunan.sort(key=lambda p: not any(a == s or a.startswith(s + " ") for a in adlar[p["id"]]))
        return bulunan[:12]

    def _arama_adlari(self, p: dict) -> set[str]:
        if y := self.yapim(p["id"]):
            return {sade(y.ad), sade(y.ozgun), *y.adlar}
        return set(self.kimlikli[p["id"]]["adlar"]) | {sade(p["name"])}


def _yapim_bul(adlar: list[str], yil: int, kimlikli: bool) -> Yapim | None:
    """Adla: aynı adlılardan yılı en yakın olan. Kimliği bilinen ama tabloda olmayan
    yapımda (aynı adlı başka dizi) yıl da tutmalı."""
    aday = [y for a in adlar for y in _GENIS_AD.get(a, [])]
    if not aday:
        # "Miraculous, les aventures de Ladybug et Chat Noir", "Mucize: …"
        aday = [y for a in adlar for n, l in _GENIS_AD.items() if len(n) >= 5 and a.startswith(n + " ") for y in l]
        kimlikli = True
    aday = [y for y in aday if not y.film]
    if kimlikli and yil:
        aday = [y for y in aday if abs(y.yil - yil) <= 2]
    elif kimlikli:
        aday = []
    return min(aday, key=lambda y: abs(y.yil - yil)) if aday else None


def _kapak(vid: str) -> str:
    return f"https://i.ytimg.com/vi/{vid}/mqdefault.jpg"


def _onizleme(kimlik: str, ad: str, yil: int, dizi: bool, adet: int, kapak: str = "") -> dict:
    return {
        "id": kimlik, "kind": "Series" if dizi else "Movie", "stype": "series" if dizi else "movie", "name": ad,
        "poster": _kapak(kapak) if kapak else f"https://images.metahub.space/poster/medium/{kimlik}/img", "year": str(yil) if yil else None,
        "background": _kapak(kapak) if kapak else f"https://images.metahub.space/background/medium/{kimlik}/img", "rating": None, "description": None, "genres": [], "adet": adet,
    }


# ------------------------------------------------------------------ filmler

_FILM_SUS = re.compile(
    r"\b(turkce|tr|dublaj\w*|film\w*|sinema\w*|izle|4k|uhd|f?hd|full|tek parca|aksiyon|korku|gerilim|dram|komedi|macera|bilim kurgu|suc|savas|western|fantastik|polisiye|gizem|biyografi|"
    r"romantik|yapim|animasyon|aile|zombi|yabanci|weco|sinemood\w*|simdi|yerli|orijinal|basrolde|ozel|bolum\w*|dizi\w*|sezon)\b"
)


def _film(kanal: str, vid: str, sure: int, baslik: str) -> dict | None:
    """'Suç Zinciri (Electric Slide) | 2014 | Türkçe Dublajlı Film', 'Beyaz Kuş - White Bird | Türkçe Dublaj…'"""
    k, t = KANALLAR[kanal], sade(baslik)
    if k.film and (e := FILMLER.get(vid)):
        return {"ad": e.ad, "ham": [e.ad, e.ozgun], "adlar": list(dict.fromkeys((sade(e.ad), sade(e.ozgun)))), "yil": e.yil,
                "video": {"id": vid, "ad": e.ad, "kanal": k.ad, "sure": sure, "sezon": None, "bolum": None, "uzun": False}}
    if not k.film or sure > 4 * 3600 or not DUBLAJ.search(t) or ASLA.search(t) or re.search(r"\b(derleme\w*|marat\w+|\d+ ?sezon|\d+ ?bolum|bolum \d+|part ?\d)\b", t):
        return None
    baslik = re.sub(r"#\S+", " ", baslik)
    yil = [int(x) for x in re.findall(r"\b(19[3-9]\d|20[0-3]\d)\b", re.sub(r"^[^|(]*", "", baslik))]
    adlar: list[str] = []
    for p in _parcala(baslik):
        # özgün ad parantez içinde olabilir; oyuncu listesi (virgüllü) ad değildir
        for x in [re.sub(r"\([^)]*\)?", " ", p), *re.findall(r"\(([^)]+)\)?", p)]:
            # "The Line Aka La Line"
            for z in re.split(r"\baka\b", x, flags=re.I):
                z = _temiz(z)
                y = sade(z)
                if len(y) >= 2 and "," not in z and "&" not in z and not re.fullmatch(r"(19|20)\d\d", y) and (not _FILM_SUS.search(y) or (not adlar and not DUBLAJ.search(y))):
                    adlar.append(z)
    if not adlar:
        return None
    ad = re.split(r"\s+(?:Türkçe|TÜRKÇE)\s", adlar[0])[0]
    if ad.isupper():
        ad = " ".join(w[0] + w[1:].replace("I", "ı").replace("İ", "i").lower() for w in ad.split()).replace("Robın", "Robin")
    sadeler = list(dict.fromkeys([sade(ad), *(sade(a) for a in adlar[:4])]))
    return {"ad": ad, "ham": adlar[:4], "adlar": sadeler, "yil": yil[0] if yil else 0,
            "video": {"id": vid, "ad": ad, "kanal": k.ad, "sure": sure, "sezon": None, "bolum": None, "uzun": False}}


def _cinemeta(yol: str) -> dict:
    import httpx

    r = httpx.get(f"https://v3-cinemeta.strem.io/{yol}.json", timeout=20, follow_redirects=True, headers={"User-Agent": "Mozilla/5.0"})
    r.raise_for_status()
    return r.json()


def film_kimligi(f: dict, sor: Callable[[str], dict] = _cinemeta) -> dict:
    """Filmin katalogdaki karşılığı: {id, yil} ya da {}. Ad tutmalı; yıl bilinmiyorsa
    süre de tutmalı, yoksa aynı adlı başka film açılırdı."""
    from urllib.parse import quote

    # özgün ad genelde ikinci sırada
    sira = f["ham"][1:] + f["ham"][:1]
    for q in dict.fromkeys(sira):
        if len(sade(q)) < 3:
            continue
        for m in (sor(f"catalog/movie/top/search={quote(q, safe='')}").get("metas") or [])[:6]:
            n, y = sade(m.get("name") or ""), int((re.findall(r"\d{4}", str(m.get("releaseInfo") or "")) or [0])[0])
            if not str(m.get("id") or "").startswith("tt") or not any(difflib.SequenceMatcher(None, n, a).ratio() >= 0.9 for a in f["adlar"]):
                continue
            if f["yil"]:
                if y and abs(y - f["yil"]) <= 1:
                    return {"id": m["id"], "yil": y}
                continue
            sure = re.search(r"\d+", str((sor(f"meta/movie/{m['id']}").get("meta") or {}).get("runtime") or ""))
            if sure and abs(int(sure[0]) - f["video"]["sure"] / 60) <= 7:
                return {"id": m["id"], "yil": y}
    return {}


# ------------------------------------------------------------------ kanal listesi


def _kanal_al(kanal: str, en_cok: int | None) -> list[list]:
    from yt_dlp import YoutubeDL

    ayar = {"quiet": True, "no_warnings": True, "extract_flat": True, "skip_download": True, "cachedir": False, "playlistend": en_cok or 8000,
            # başlıklar Türkçe gelsin (yoksa sunucunun diline göre çevrilmiş olabilir)
            "extractor_args": {"youtube": {"lang": ["tr"]}}}
    with YoutubeDL(ayar) as ydl:
        info = ydl.extract_info(f"https://www.youtube.com/channel/{kanal}/videos", download=False) or {}
        videolar = [e for e in info.get("entries") or [] if e and e.get("id")]
        # YouTube bu sayfayı arada bir yarım veriyor (60 video yerine 8): az gelirse yüklemeler listesine de bakılır
        if not en_cok and len(videolar) < 100:
            try:
                ek = ydl.extract_info(f"https://www.youtube.com/playlist?list=UU{kanal[2:]}", download=False) or {}
                var = {e["id"] for e in videolar}
                videolar += [e for e in ek.get("entries") or [] if e and e.get("id") and e["id"] not in var]
            except Exception as h:  # yt-dlp hataları çok çeşitli; eldekiyle yetinilir
                log.warning("yüklemeler alınamadı %s: %s", KANALLAR[kanal].ad, h)
    en_kisa = 40 * 60 if KANALLAR[kanal].film else EN_KISA
    if KANALLAR[kanal].surum:       # binlerce sahnesi saklanmaz
        return [[kanal, e["id"], int(e["duration"]), e["title"]] for e in videolar
                if (e.get("duration") or 0) >= _SURUM_EN_KISA and _surum_bolumu(e.get("title") or "")]
    return [[kanal, e["id"], int(e.get("duration") or 0), e.get("title") or ""] for e in videolar
            if (e.get("duration") or 0) >= en_kisa]


class Liste:
    """Kanal listeleri diskte kanal başına bir dosyada; bellekte yalnız dizin ve tarihler."""

    def __init__(self, klasor: Path):
        self.klasor = klasor / "resmi_kanallar"
        self.film_dosya = klasor / "resmi_filmler.json"
        self.klasor.mkdir(parents=True, exist_ok=True)
        self.filmler: dict[str, dict] = self._oku(self.film_dosya) or {}     # video → {id, yil, bakildi}
        self.altyazi_dosya = klasor / "resmi_altyazili.json"
        self.altyazi: dict[str, dict] = self._oku(self.altyazi_dosya) or {}     # özgün ad → {id, yil, bakildi}
        self.eski = klasor / "resmi_dublaj.json"
        self.kart_dosya = klasor / "resmi_kartlar.json"
        self.kartlar: dict[str, dict] = self._oku(self.kart_dosya) or {}     # dizi → {"kart": {video: [sezon, bölüm] | null}, "yeniden": an | 0}
        self.eslenen: set[str] = set()
        self.kilit = threading.Lock()
        self.dizin = Dizin(())      # kurulması saniyeler sürer, arka planda yapılır

    @staticmethod
    def _oku(dosya: Path):
        try:
            return json.loads(dosya.read_text("utf-8"))
        except (OSError, ValueError):
            return None

    @staticmethod
    def _yaz(dosya: Path, veri) -> None:
        gecici = dosya.with_suffix(".yeni")
        gecici.write_text(json.dumps(veri, ensure_ascii=False), "utf-8")
        os.replace(gecici, dosya)

    def _satirlar(self):
        """Satırlar kanal kanal okunur, hepsi birden bellekte durmaz. Yeni
        listesi alınmamış kanalda önceki sürümün listesi kullanılır."""
        eskiler = self._oku(self.eski) if self.eski.exists() else None
        for kanal in KANALLAR:
            e = self._oku(self.klasor / f"{kanal}.json") or (eskiler or {}).get(kanal)
            yield from (e or {}).get("videolar", [])

    def kur(self) -> None:
        self.dizin = Dizin(self._satirlar(), self.filmler, self.altyazi)

    def tazele(self, al: Callable[[str, int | None], list[list]] = _kanal_al) -> bool:
        """Zamanı gelen kanalları alır; değişen olduysa dizini yeniden kurar."""
        degisti = 0
        for kanal in KANALLAR:
            dosya, simdi = self.klasor / f"{kanal}.json", time.time()
            e = self._oku(dosya)
            tam = not e or simdi - e["tam"] > TAM_YENILE
            if e and simdi - e["bakildi"] < YENI_BAK:
                continue
            try:
                yeni = al(kanal, None if tam else 60)
            except Exception as h:  # yt-dlp hataları çok çeşitli; eldeki liste kalır
                log.warning("kanal alınamadı %s: %s", KANALLAR[kanal].ad, h)
                continue
            if tam:
                # geçici kesinti listeyi boşaltmasın
                if e and len(yeni) < len(e["videolar"]) // 2:
                    log.warning("kanal eksik geldi %s: %d", KANALLAR[kanal].ad, len(yeni))
                    self._yaz(dosya, {**e, "bakildi": simdi})   # yarım saatte bir baştan alınmasın
                    continue
                degisti += not e or yeni != e["videolar"]
                self._yaz(dosya, {"tam": simdi, "bakildi": simdi, "videolar": yeni})
            else:
                var = {v[1] for v in yeni}
                degisti += bool(var - {v[1] for v in e["videolar"]})
                self._yaz(dosya, {**e, "bakildi": simdi, "videolar": yeni + [v for v in e["videolar"] if v[1] not in var]})
            # ilk kurulumda gelenler hemen görünsün
            if degisti and degisti % 10 == 0:
                self.kur()
        if degisti:
            self.kur()
        return bool(degisti)

    def kartla(self, kimlik: str, v: list[dict], sor: Callable[[str, str, dict], dict] | None) -> tuple[list[dict], bool]:
        """Videolara katalogdaki bölümü ekler. Bilinmeyen video varsa eşleme arkada başlar: (videolar, bitti mi)"""
        k = self.kartlar.get(kimlik) or {"kart": {}, "yeniden": 0}
        bilinen = k["kart"]
        kalan = [x for x in v if not x["uzun"] and not x.get("kart")]
        yeni = any(x["id"] not in bilinen for x in kalan) or (k["yeniden"] and time.time() > k["yeniden"])
        if sor and yeni and kimlik in _KIMLIK and re.fullmatch(r"tt\d+", kimlik):
            with self.kilit:
                basla = kimlik not in self.eslenen
                self.eslenen.add(kimlik)
            if basla:
                threading.Thread(target=self._esle, args=(kimlik, v, sor), daemon=True, name="dublaj-esle").start()
        return [{**x, "kart": x.get("kart") or (None if x["uzun"] else bilinen.get(x["id"]))} for x in v], kimlik not in self.eslenen

    def _esle(self, kimlik: str, v: list[dict], sor: Callable[[str, str, dict], dict]) -> None:
        eski = (self.kartlar.get(kimlik) or {}).get("kart", {})
        kart = {x["id"]: eski.get(x["id"]) for x in v if not x["uzun"] and not x.get("kart")}
        yeniden = 0.0
        try:
            dolu = {tuple(x["kart"]) for x in v if x.get("kart")} | {tuple(b) for b in kart.values() if b}
            bolumler = [e for e in dublaj_esle.katalog(kimlik, _cinemeta, sade) if (e["s"], e["b"]) not in dolu]
            # yalnız "5. bölüm" yazan videonun neresi olduğu addan anlaşılmaz
            bos = [x for x in v if x["id"] in kart and not kart[x["id"]] and not dublaj_esle.SIRADAN.match(sade(x["ad"]))]
            b = dublaj_esle.adla(bos, bolumler, sade)
            kart.update(b)
            bos = [x for x in bos if x["id"] not in b]
            bolumler = [e for e in bolumler if (e["s"], e["b"]) not in b.values()]
            if bos and bolumler:
                kart.update(dublaj_esle.ai_ile(_KIMLIK[kimlik].ad, bos, bolumler, sor))
            log.info("dublaj eşleme %s: %d video, %d bölüm bulundu", kimlik, len(kart), sum(bool(x) for x in kart.values()))
        except Exception as h:  # ağ, bütçe, yanıt biçimi: bulunanlar kalır, sonra yeniden denenir
            log.warning("dublaj eşleme %s: %s", kimlik, type(h).__name__)
            yeniden = time.time() + 6 * 3600
        with self.kilit:
            self.kartlar[kimlik] = {"kart": kart, "yeniden": yeniden}
            self._yaz(self.kart_dosya, self.kartlar)
            self.eslenen.discard(kimlik)

    def film_coz(self, sor: Callable[[str], dict] = _cinemeta, ara_ver: float = 0.5, en_cok: int = 300) -> None:
        """Yeni filmlerin katalog kimliği; bulunamayanlara ayda bir yeniden bakılır."""
        simdi, yapilan, yeni = time.time(), 0, 0
        for f in self.dizin.filmler:
            vid = f["video"]["id"]
            if vid in FILMLER:
                continue
            b = self.filmler.get(vid)
            if b and (b.get("id") or simdi - b["bakildi"] < 30 * 86400):
                continue
            if yapilan >= en_cok:
                break
            yapilan += 1
            try:
                s = film_kimligi(f, sor)
            except Exception as h:
                log.warning("film aranamadı %s: %s", f["ad"], h)
                break
            self.filmler[vid] = {**s, "bakildi": int(simdi)}
            yeni += bool(s)
            time.sleep(ara_ver)
        if yapilan:
            self._yaz(self.film_dosya, self.filmler)
        if yeni:
            self.kur()


    def altyazi_coz(self, sor: Callable[[str], dict] = _cinemeta, ara_ver: float = 0.5) -> None:
        """Kimliği yazılmamış altyazılı dizilerin katalog kimliği; bulunamayana ayda bir yeniden bakılır."""
        simdi, yapilan, yeni = time.time(), 0, 0
        for d in altyazili.DIZILER:
            b = self.altyazi.get(d["ozgun"])
            if d.get("kimlik") or (b and (b.get("id") or simdi - b["bakildi"] < 30 * 86400)):
                continue
            try:
                s = altyazili.kimlik_bul(d, sor, sade)
            except Exception as h:
                log.warning("dizi aranamadı %s: %s", d["ozgun"], h)
                break
            yapilan += 1
            self.altyazi[d["ozgun"]] = {**s, "bakildi": int(simdi)}
            yeni += bool(s)
            time.sleep(ara_ver)
        if yapilan:
            self._yaz(self.altyazi_dosya, self.altyazi)
            log.info("altyazılı diziler: %d bakıldı, %d bulundu", yapilan, yeni)
        if yeni:
            self.kur()


_liste: Liste | None = None


def _bolum_numaralari(videolar: list[dict]) -> list[tuple[int, int, dict]]:
    """Videolara (sezon, bölüm): yazan numara, yoksa ya da doluysa sıradaki boş numara.
    Birkaç bölümlük uzun videolar "Özel" (0) sezonundadır."""
    out, dolu = [], set()
    for v in sorted(videolar, key=lambda v: not v["bolum"]):
        s = 0 if v["uzun"] else v["sezon"] or 1
        b = v["bolum"] or 1
        while (s, b) in dolu:
            b += 1
        dolu.add((s, b))
        out.append((s, b, v))
    return sorted(out, key=lambda x: (x[0] == 0, x[0], x[1]))


def yedek_detay(govde: dict) -> dict | None:
    """Katalogda hiç olmayan dizinin detayı kanalındaki videolardan yapılır. Bölümün
    hedefinde video kimliği durur ("yt:…"); `kaynak` onu geri çevirir."""
    p = govde.get("preview") if isinstance(govde.get("preview"), dict) else {}
    y = _liste.dizin.yapim(str(p.get("id") or "")) if _liste else None
    v = _liste.dizin.bilinen.get(y.kimlik) if y and not y.film else None
    if not v:
        return None
    on = _onizleme(y.kimlik, y.ad, y.yil, True, len(v), v[0]["id"])
    return {
        "preview": on, "logo": None, "description": f"{v[0]['kanal']} resmî YouTube kanalından Türkçe {'altyazılı' if v[0].get('altyazili') else 'dublajlı'} bölümler.", "rating": None, "genres": [],
        "runtime": None, "imdb_id": y.kimlik, "cast": [], "trailer": None, "tmdb_id": None, "country": None,
        "episodes": [{"season": s, "episode": b, "title": x["ad"], "overview": None, "thumbnail": _kapak(x["id"]),
                      "target": {"title": y.ad, "imdb": "yt:" + x["id"], "season": s, "episode": b, "kitsu": None, "turkish": False}}
                     for s, b, x in _bolum_numaralari(v)],
    }


def videolar(kimlik: str, ad: str = "") -> list[dict]:
    """Yapımın resmî kanallardaki Türkçe videoları, sırayla."""
    return _liste.dizin.bul(kimlik, ad, "", True) if _liste and kimlik else []


def _yedek_kaynak(govde: dict) -> list | None:
    h = govde.get("target") if isinstance(govde.get("target"), dict) else {}
    m = re.fullmatch(r"yt:([\w-]{11})", str(h.get("imdb") or ""))
    if not m:
        return None
    return [[{"hash": m[0], "title": str(h.get("title") or ""), "size": None, "seeders": None, "cached": True, "origin": "YouTube", "filename": None,
              "score": 0, "tags": [], "audio_tr": None, "sesler": []}], []]


def katalog(yol: str, govde: dict) -> list | None:
    """Çekirdeğe hiç gitmeden yanıtlanan istekler: "Türkçe dublaj" ve altyazılı Çin dizileri satırları, kanaldan
    üretilmiş bölümün kaynağı."""
    if yol == "kaynak/bul":
        return _yedek_kaynak(govde)
    if yol != "katalog/feed" or govde.get("src") not in ("Dublaj", "DublajAsya", "AltyaziAsya"):
        return None
    if not _liste or govde.get("kind") not in ("Series", "Movie"):
        return []
    n = max(int(govde.get("skip") or 0), 0)
    l = _liste.dizin.liste(govde["kind"] == "Series")
    if govde["src"] == "AltyaziAsya":
        l = _liste.dizin.altyazi_liste if govde["kind"] == "Series" else []
    if govde["src"] == "DublajAsya":
        l = [p for p in l if p["id"] in ASYA]
    return l[n:n + 50]


def katalog_ekle(yol: str, govde: dict, sonuc) -> None:
    """Arama sonucunun başına Türkçe adı aranan yapımları koyar."""
    if not _liste or not isinstance(sonuc, list) or govde.get("kind") not in ("Series", "Movie"):
        return
    q = govde.get("query") if yol == "katalog/catalog" else None
    if yol == "katalog/feed" and isinstance(govde.get("src"), dict) and not govde.get("skip"):
        q = govde["src"].get("Search")
    if not isinstance(q, str) or not q.strip():
        return
    var = {p.get("id"): p for p in sonuc if isinstance(p, dict)}
    bizim = _liste.dizin.ara(q[:100], govde["kind"] == "Series")
    # katalogda da varsa onun kaydı (özeti, puanı) kullanılır
    bas = [{**p, **{k: v for k, v in var.get(p["id"], {}).items() if v and k != "name"}} for p in bizim]
    kimlikler = {p["id"] for p in bas}
    sonuc[:] = bas + [p for p in sonuc if not isinstance(p, dict) or p.get("id") not in kimlikler]


def make_router(current_account: Callable[..., int], klasor: Path, sor: Callable[[str, str, dict], dict] | None = None, arka_planda: bool = True) -> APIRouter:
    global _liste
    r = APIRouter()
    _liste = liste = Liste(klasor)

    def dongu():
        liste.kur()
        while True:
            try:
                liste.tazele()
                liste.film_coz()
                liste.altyazi_coz()
            except Exception:
                log.exception("resmî dublaj listesi tazelenemedi")
            time.sleep(1800)

    if arka_planda:
        threading.Thread(target=dongu, daemon=True, name="resmi-dublaj").start()

    @r.get("/api/dublaj/resmi")
    def resmi(ad: str = "", ad_tr: str = "", id: str = "", dizi: bool = True, yil: int = 0, sezon: int | None = None, bolum: int | None = None,
              acc: int = Depends(current_account)):
        v = liste.dizin.bul(id[:20], ad[:200], ad_tr[:200], dizi, yil)
        tamam = True
        if dizi:
            v, tamam = liste.kartla(id, v, sor)
            # oynatıcıdaki "Sonraki bölüm" listenin sırasını izler
            v.sort(key=lambda x: (0, *x["kart"]) if x.get("kart") else (1,))
        v = [{**x, "bu": bolum is not None and x.get("kart") is not None and list(x["kart"]) == [sezon, bolum]} for x in v]
        return {"videolar": v[:1200], "toplam": len(v), "eslesti": tamam}

    @r.get("/api/dublaj/yapimlar")
    def yapimlar(dizi: bool = True, acc: int = Depends(current_account)):
        return {"yapimlar": liste.dizin.liste(dizi)}

    return r
