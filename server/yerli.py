"""Türk dizi ve filmleri: yapımın resmî YouTube kanalındaki tam bölüm ya da film.

  GET /api/youtube/yerli?id=tt7129362&kind=Series&ad=The%20Pit&sezon=2&bolum=2
      → { "video": {id, ad, kanal, sure} | null }

Yapımın özgün adı, ülkesi ve bölüm listesi çekirdekten alınır; Türk yapımı değilse
yanıt null olur. Türk dizilerinde YouTube başlıkları sezonlar boyunca sayar
(2. sezonun 2. bölümü = 35. bölüm), numara bölüm listesinden çıkarılır.
Yalnız YouTube'un onayladığı (tikli) ve adı yapımla, yayıncıyla ya da yapımcıyla
aynı olan kanallar kabul edilir; kullanıcıların yüklediği kopyalar kullanılmaz.
"""

from __future__ import annotations

import logging
import re
import threading
import time
from typing import Any, Callable

from fastapi import APIRouter, Depends

from dublaj import sade
from youtube import _ydl_ayar

log = logging.getLogger("naphian.yerli")

# Yapımların kendi adına açılmış kanallar dışında kabul edilen hak sahipleri
DIZI_KANALI = {
    "kanal d", "kanal d arsiv", "show tv", "atv", "star tv", "tv8", "now", "now tv", "fox turkiye", "fox tv", "trt", "trt 1", "trt dizi",
    "trt cocuk", "trt arsiv", "trt diyanet cocuk", "tabii", "erler film turker inanoglu", "besiktas kultur merkezi bkm", "bkm", "ay yapim",
    "tims b productions", "d productions", "fanatik nostalji diziler", "pana film", "bozdag film", "dusyeri", "medyapim", "o3 medya",
}
FILM_KANALI = {
    "arzu film", "avsar film", "most production", "taff pictures", "fanatik film", "fanatik film yerli", "fanatik klasik film", "pana film",
    "boyut film", "gulsah film", "muhtesem film", "erler film turker inanoglu", "erler film", "nulook production", "weco film", "bkm",
    "besiktas kultur merkezi bkm", "sugarworkz", "trt 1", "trt", "ozen film", "ugur film", "kemal film", "bocek yapim", "kurtlar vadisi pusu",
}
# YouTube'da kısa adıyla yayınlananlar
KISA = {"behzat c bir ankara polisiyesi": "behzat c"}

# Resmî kanalda birkaç sürümü olan filmlerde kesilmemiş olanı (IMDb → video).
# Salako: "FULL HD" sürümünde (lSu7Wc5lgXc) 8:30 dolayındaki 90 saniyelik sahne yok.
KESILMEMIS = {
    "tt0253623": {"id": "_ngiW8VDcx0", "ad": "Salako | Restorasyonlu 4K", "kanal": "ARZU FİLM", "sure": 5205},
}
# yt-dlp'nin video gerçekten yoksa söyledikleri (sunucunun bot sanılması bunlardan değil)
KALKMIS = re.compile(r"video (is )?(unavailable|not available|private)|private video|has been removed|no longer available|account .*terminated", re.I)

KOTU = re.compile(
    r"\b(fragman\w*|trailer|teaser|kamera arkasi|tanitim\w*|ozet\w*|sahne\w*|klip\w*|shorts|reaction|tepki\w*|kisa versiyon|tum bolumler\w*|"
    r"en sevilen|en iyi\w*|kolaj\w*|derleme\w*|neler oldu|canli|muzik\w*|english|subtitles?|with|epizoda|capitulo|episodio|episode)\b"
)
# bölüm numarasından önce yapım adının yanında durabilen sözler
ONCE = re.compile(r"\b(sansursuz|full|hd|4k|yeni|tek parca|tam|dizisi|\d{1,2} sezon|sezon \d{1,2})\b")


def _bitisik(s: str) -> str:
    return sade(s).replace(" ", "")


def _adlar(*ad: str) -> list[str]:
    out = []
    for a in (sade(x) for x in ad):
        for b in (a, KISA.get(a, "")):
            if len(b) >= 2 and b not in out:
                out.append(b)
    return out


def kanal_uygun(kanal: str, adlar: list[str], dizi: bool) -> bool:
    k = sade(kanal)
    # 'tabii resmi', 'TRT 1 Official' gibi ekli kanal adları da hak sahibidir
    yalin = re.sub(r" (dizi|dizisi|resmi|official|tv|film)$", "", k)
    if k in (DIZI_KANALI if dizi else FILM_KANALI) or yalin in (DIZI_KANALI if dizi else FILM_KANALI):
        return True
    yalin = yalin.replace(" ", "")
    return any(yalin == a.replace(" ", "") for a in adlar)


def bolum_mu(baslik: str, adlar: list[str], bolum: int, sezon: int | None, sira: int | None) -> bool:
    """'Çukur 35. Bölüm', '#SANSÜRSÜZ Ezel 12. Bölüm', 'Çukur 2. Sezon 2. Bölüm (Full HD)'"""
    t = sade(baslik)
    if KOTU.search(t):
        return False
    m = re.search(r"\b(\d{1,4}) ?bolum\b", t)
    if not m:
        return False
    once = t[:m.start()]
    s = re.search(r"\b(\d{1,2}) sezon\b|\bsezon (\d{1,2})\b", once)
    if s:
        if (int(s[1] or s[2]), int(m[1])) != (sezon, sira):
            return False
    elif int(m[1]) != bolum:
        return False
    ad = ONCE.sub(" ", once).replace(" ", "")
    # 'Ezel - Ezel 15.Bölüm'
    return any(ad in (a.replace(" ", ""), a.replace(" ", "") * 2) for a in adlar)


def film_mi(baslik: str, adlar: list[str], yil: int) -> bool:
    if KOTU.search(sade(baslik)):
        return False
    y = [int(x) for x in re.findall(r"\b(19[3-9]\d|20[0-3]\d)\b", baslik)]
    if yil and y and all(abs(x - yil) > 1 for x in y) and not any(str(x) in a for x in y for a in adlar):
        return False
    parca = [re.sub(r"\b(full|hd|4k|uhd|film|filmi|izle|tek parca|turk|yerli|restorasyonlu|sansursuz|1080p|ultra)\b", " ", sade(re.sub(r"\([^)]*\)", " ", p)))
             for p in re.split(r"\s*[|•]\s*|\s+[-–—]\s+|\s*\[|\]", baslik)]
    yalin = {p.replace(" ", "") for p in parca} | {_bitisik(re.sub(r"\([^)]*\)", " ", p)) for p in re.split(r"\s*[|•]\s*", baslik)}
    # 'Eşkıya 1996'
    yalin |= {p[:-4] for p in yalin if yil and p.endswith(str(yil))}
    return any(a.replace(" ", "") in yalin for a in adlar)


def _cocuk(liste: list[dict], adlar: list[str]) -> bool:
    """Aynı yapımın 35 dakikadan uzun bölümü görünmüyorsa kısa bölümlü (çizgi film) sayılır;
    yoksa dizilerden kesilmiş sahneler bölüm sanılırdı."""
    for e in liste:
        m = re.search(r"\b(\d{1,4}) ?bolum\b", sade(e.get("title") or ""))
        if m and (e.get("duration") or 0) >= 35 * 60 and bolum_mu(e["title"], adlar, int(m[1]), None, None):
            return False
    return True


def _ortak(kanal: str, adlar: list[str], dizi: bool) -> bool:
    """Ortak yayın: arama 'Kızılcık Şerbeti ve Show TV', 'X ve 3 diğer kanal' der ya da hiç
    ad vermez. Asıl kanal ve onayı ayrıca sorulur."""
    return not kanal or any(kanal_uygun(k, adlar, dizi) for k in kanal.split(" ve ")[:-1])


def sec(liste: list[dict], adlar: list[str], dizi: bool, bolum: int, sezon: int | None, sira: int | None, yil: int, sure: int) -> list[dict]:
    """Uygun videolar, en iyisi başta. Kanal adı boş gelenler (ortak yayın) de kalır."""
    if dizi:
        # çoğu ana kuşak dizisi 45-150 dk; kısa yapımda (çizgi film) süreye göre
        en_az = sure * 60 * 0.6 if 5 <= sure < 45 else 35 * 60
        if sure < 5 and _cocuk(liste, adlar):
            en_az = 9 * 60
        en_cok = 225 * 60
    else:
        en_az = sure * 60 * 0.85 if sure >= 40 else 55 * 60
        en_cok = sure * 60 * 1.15 if sure >= 40 else 210 * 60
    uygun = []
    for e in liste:
        s, t = e.get("duration") or 0, e.get("title") or ""
        if not e.get("id") or not en_az <= s <= en_cok:
            continue
        if not (bolum_mu(t, adlar, bolum, sezon, sira) if dizi else film_mi(t, adlar, yil)):
            continue
        if not (e.get("channel_is_verified") and kanal_uygun(e.get("channel") or "", adlar, dizi)) and not _ortak(e.get("channel") or "", adlar, dizi):
            continue
        uygun.append(e)
    if not uygun:
        return []
    # en çok izlenen asıl yayındır; aynı uzunlukta yenilenmiş görüntülüsü varsa o açılır
    asil = max(uygun, key=lambda e: e.get("view_count") or 0)

    def puan(e: dict) -> tuple:
        t = sade(e["title"])
        yakin = abs(e["duration"] - asil["duration"]) <= asil["duration"] * 0.12
        return (yakin, 2 if "4k" in t.split() else 1 if "hd" in t.split() else 0, e.get("view_count") or 0)

    return sorted(uygun, key=puan, reverse=True)


def _ara(q: str, n: int) -> list[dict]:
    from yt_dlp import YoutubeDL

    ayar = _ydl_ayar(extract_flat="in_playlist", extractor_args={"youtube": {"lang": ["tr"]}})
    with YoutubeDL(ayar) as ydl:
        return [e for e in (ydl.extract_info(f"ytsearch{n}:{q}", download=False) or {}).get("entries") or [] if e]


def _kanal(vid: str) -> tuple[str, bool]:
    from yt_dlp import YoutubeDL

    with YoutubeDL(_ydl_ayar()) as ydl:
        i = ydl.extract_info(f"https://www.youtube.com/watch?v={vid}", download=False, process=False) or {}
    return i.get("channel") or i.get("uploader") or "", bool(i.get("channel_is_verified"))


def bul(ad: str, ad2: str = "", dizi: bool = True, bolum: int = 0, sezon: int | None = None, sira: int | None = None,
        yil: int = 0, sure: int = 0, ara: Callable[[str, int], list[dict]] = _ara, kanal: Callable[[str], tuple[str, bool]] = _kanal) -> dict | None:
    adlar = _adlar(ad, ad2)
    if not adlar or (dizi and bolum < 1):
        return None
    kisa = "Behzat Ç." if sade(ad) in KISA else ad
    sorgular = [f"{kisa} {bolum}. Bölüm", f"{kisa} {bolum}. Bölüm full bölüm"] if dizi else [f"{ad} tek parça film", f"{ad} {yil or ''} full film izle"]
    for q in sorgular:
        for e in sec(ara(q, 10), adlar, dizi, bolum, sezon, sira, yil, sure)[:3]:
            k = e.get("channel") or ""
            if not e.get("channel_is_verified"):     # ortak yayın
                k, onayli = kanal(e["id"])
                if not (onayli and kanal_uygun(k, adlar, dizi)):
                    continue
            return {"id": e["id"], "ad": e["title"], "kanal": k, "sure": int(e["duration"])}
    return None


def kesilmemis(imdb: str, al: Callable[[str], tuple[str, bool]] = _kanal) -> dict | None:
    """Elle seçilmiş kesilmemiş sürüm. Video kalkmışsa None döner, her zamanki arama yapılır.
    YouTube sunucuyu bot sanıp yanıt vermezse de bu sürüm verilir: sayfa gömülü oynatıcıyla açar."""
    v = KESILMEMIS.get(imdb)
    if not v:
        return None
    try:
        al(v["id"])
    except Exception as h:  # yt-dlp hataları çok çeşitli
        log.warning("kesilmemiş sürüm %s: %s", imdb, h)
        if KALKMIS.search(str(h)):
            return None
    return dict(v)


def numara(bolumler: list[dict], sezon: int, bolum: int) -> int:
    """Bölümün dizinin başından beri kaçıncı olduğu. Sezonda kaldığı yerden süren
    numaralarla (27, 28…) ya da 1'den başlayanlarla aynı sonucu verir."""
    sira = sorted({(b.get("season") or 0, b.get("episode") or 0) for b in bolumler if (b.get("season") or 0) > 0 and (b.get("episode") or 0) > 0})
    return sira.index((sezon, bolum)) + 1 if (sezon, bolum) in sira else 0


def make_router(current_account: Callable[..., int], cekirdek: Callable[[str, dict], Any], ara=bul) -> APIRouter:
    r = APIRouter()
    kilit = threading.Lock()
    videolar: dict[tuple, tuple[float, dict | None]] = {}
    yapimlar: dict[str, tuple[float, dict | None]] = {}

    def sakla(bellek: dict, anahtar, sn: float, deger) -> None:
        with kilit:
            if len(bellek) > 5000:
                bellek.clear()
            bellek[anahtar] = (time.time() + sn, deger)

    def yapim(id: str, kind: str, stype: str, ad: str) -> dict | None:
        """Türk yapımıysa {ad, ad2, yil, sure, bolumler}"""
        with kilit:
            e = yapimlar.get(id)
        if e and e[0] > time.time():
            return e[1]
        dizi = kind != "Movie"
        m = cekirdek("katalog/meta", {"preview": {"id": id, "kind": kind, "stype": stype or ("series" if dizi else "movie"), "name": ad, "genres": []}})
        ek = {}
        try:
            tid = m.get("tmdb_id") or (cekirdek("tmdb/find_imdb", {"imdb": m["imdb_id"], "tv": dizi}) if m.get("imdb_id") else None)
            ek = cekirdek("tmdb/extras", {"id": tid, "tv": dizi}) if tid else {}
        except Exception as h:
            log.warning("tmdb %s: %s", id, h)
        turk = ek.get("original_language") == "tr" or (not ek and "turkey" in (m.get("country") or "").lower())
        on = m.get("preview") or {}
        v = {
            "imdb": m.get("imdb_id") or id, "ad": ek.get("original_title") or on.get("name") or ad, "ad2": ad,
            "yil": int((re.findall(r"^\d{4}", on.get("year") or "") or ["0"])[0]),
            "sure": int((re.findall(r"\d+", m.get("runtime") or "") or ["0"])[0]),
            "bolumler": m.get("episodes") or [],
        } if turk else None
        sakla(yapimlar, id, 3600, v)
        return v

    @r.get("/api/youtube/yerli")
    def yerli(id: str, kind: str = "Series", ad: str = "", stype: str = "", sezon: int | None = None, bolum: int | None = None,
              acc: int = Depends(current_account)):
        kind = kind.capitalize()
        if len(id) > 80 or kind not in ("Series", "Movie"):
            return {"video": None}
        a = (id, sezon, bolum)
        with kilit:
            e = videolar.get(a)
        if e and e[0] > time.time():
            return {"video": e[1]}
        try:
            y = yapim(id, kind, stype[:20], ad[:200])
            if not y:
                return {"video": None}
            n = numara(y["bolumler"], sezon or 0, bolum or 0) if kind == "Series" else 0
            v = kesilmemis(y["imdb"]) if kind == "Movie" else None
            v = v or ara(y["ad"], y["ad2"], kind == "Series", n, sezon, bolum, y["yil"], y["sure"])
        except Exception as h:  # yt-dlp hataları çok çeşitli; kullanıcı öbür kaynaktan izler
            log.warning("yerli arama %s %s: %s", id, bolum, h)
            return {"video": None}
        # yeni bölüm yayınlanınca bulunabilsin diye "yok" yanıtı kısa süre tutulur
        sakla(videolar, a, 24 * 3600 if v else 1800, v)
        return {"video": v}

    return r
