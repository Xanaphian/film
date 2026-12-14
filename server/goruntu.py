"""Çözünürlük seçimi: bilgisayarda ve telefonda izlenen film 1080p / 720p / 480p olarak verilir.

İzlenen kopya canlı küçültülebiliyorsa o küçültülür. 4K ise (ya da ağır HEVC) filmin küçük bir
kopyası bulunur; görüntü ondan, ses izlenen kopyadan alınır. Böylece Türkçe dublaj yalnız 4K
kopyada olsa da bütün çözünürlüklerde çalar. Yayının zaman çizgisi izlenen kopyanınkiyle aynıdır:
altyazı, kaldığın yer, bölüm sonu değişmez; oynatıcı yalnız adresi değiştirir.

  POST /api/goruntu {url, hash, target, boy, dil?, ses_no?, bas?, cihaz} → {"is": kimlik}
  GET  /api/goruntu/<is>      (en çok 20 sn bekler)
      → {"durum": "bekle"} | {"durum": "hazir", "yol": ".../liste.m3u8"} | {"durum": "olmadi", "neden": "..."}
  POST /api/goruntu/kapat {cihaz}   asıl kopyaya dönüldü
Hazırlık 5-60 sn sürer; oynatıcı bu sırada elindeki kopyayı oynatır.
"""

from __future__ import annotations

import asyncio
import json
import logging
import re
import secrets
import threading
import time
from concurrent.futures import Future, ThreadPoolExecutor
from typing import Callable, Literal

from fastapi import APIRouter, Depends, HTTPException
from pydantic import BaseModel, Field

from aktar import izinli
from hafif import Oturum, _bak_ya_da_bos, _ortak_iz, oturum_ac, oturum_kapat
from ses_esle import esle

log = logging.getLogger("naphian")

ADAY = 4                # denenecek en çok küçük kopya
AGIR = re.compile(r"2160p|\b4k\b|\buhd\b|dolby.?vision|\bdv\b|\bdovi\b|remux|true.?hd|\bdts|\bav1\b|bdremux|\bm2ts\b", re.I)
COK_AGIR = re.compile(r"remux|\bav1\b|bdremux|\bm2ts\b|60.?fps|\brife\b|upscal", re.I)     # 4K kopya aranırken elenenler
KOTU = re.compile(r"\b(3d|h?-?sbs|pre.?hd|li ?ne|hdts|telesync)\b", re.I)
DORT_K = re.compile(r"2160p|\b4k\b|\buhd\b", re.I)
EN_COK_4K = 32000       # kbit/sn: tarayıcının önden yükleyebildiği, ev bağlantısının rahat taşıdığı 4K
HEVC = re.compile(r"x265|h\.?265|hevc|10.?bit", re.I)
KUCUK = re.compile(r"720p|576p|480p|360p|x265|h\.?265|hevc", re.I)
VIDEO_UZ = ("mkv", "mp4", "avi", "m2ts", "ts", "webm", "mov", "m4v", "wmv")
# videodaki dil kodu → kaynak listesindeki (ISO 639-1)
DIL = {"eng": "en", "ger": "de", "deu": "de", "tur": "tr", "fre": "fr", "fra": "fr", "spa": "es", "ita": "it", "jpn": "ja", "kor": "ko", "rus": "ru",
       "chi": "zh", "zho": "zh", "por": "pt", "hin": "hi", "ara": "ar", "dan": "da", "swe": "sv", "nor": "no", "nob": "no", "dut": "nl", "nld": "nl", "pol": "pl",
       "per": "fa", "fas": "fa", "heb": "he", "tha": "th", "ukr": "uk", "gre": "el", "ell": "el", "fin": "fi", "hun": "hu", "cze": "cs", "ces": "cs"}


class GoruntuIn(BaseModel):
    url: str = Field(max_length=2000)
    hash: str = Field(default="", max_length=80)
    target: dict = Field(default={})
    boy: Literal[480, 720, 1080]
    dil: list[str] = Field(default=[], max_length=8)    # çalan sesin dili (ISO 639-2/1)
    ses_no: int | None = Field(default=None, ge=0, le=64)       # çalan ses izi (biliniyorsa)
    bas: float = Field(default=0, ge=0, le=86400)
    cihaz: str = Field(min_length=1, max_length=40)


class KapatIn(BaseModel):
    cihaz: str = Field(min_length=1, max_length=40)


class Olmadi(Exception):
    pass


def _ad(k: dict) -> str:
    return f"{k.get('title') or ''} {k.get('filename') or ''}"


def _sade(x: str) -> str:
    return re.sub(r"[^a-z0-9]+", " ", x.lower()).strip()


def adaylar(liste: list[dict], asil: str, sure: float, boy: int, diller: list[str], baslik: str) -> list[dict]:
    """Görüntüsü kullanılabilecek küçük kopyalar, en uygunu önde (tv.html kucukKopya ile aynı ölçüler)."""
    bizde = {DIL.get(d, d) for d in diller if d and d not in ("und", "mul")}
    baslik = _sade(baslik)
    out = []
    for k in liste:
        ad, kbit = _ad(k), (k.get("size") or 0) * 8 / sure / 1000
        if (not k.get("cached") or k.get("hash") == asil or str(k.get("hash")).startswith("yt:") or "CAM" in (k.get("tags") or [])
                or KOTU.search(ad) or (boy == 1080 and KUCUK.search(ad))):
            continue
        if boy == 2160:
            if not DORT_K.search(ad) or COK_AGIR.search(ad) or not 6000 < kbit < EN_COK_4K:
                continue
        elif AGIR.search(ad) or not 450 < kbit < 16000:
            continue
        p = min(k.get("score") or 0, 300) / 10
        sesler = set(k.get("sesler") or [])
        # zaman, iki kopyada da olan bir dilin sesinden ölçülür
        if sesler and "*" not in sesler and bizde and not sesler & bizde:
            p -= 700
        if baslik and baslik in _sade(ad):
            p += 150
        if HEVC.search(ad) and boy != 2160:
            p -= 120
        if boy != 2160 and re.search("1080p" if boy == 1080 else "720p", ad, re.I):
            p += 80
        if re.search(r"\b(480p|360p|xvid)\b", ad, re.I):
            p -= 40
        if boy != 2160 and re.search(r"\bhdr", ad, re.I):
            p -= 50
        if re.search(r"\bx264\b|h\.?264|\bavc\b", ad, re.I):
            p += 10
        if p > -300:
            out.append((p, k))
    return [k for _, k in sorted(out, key=lambda x: -x[0])[:ADAY]]


def dosya_sec(dosyalar: list[dict], h: dict, ipucu: str | None) -> dict | None:
    def ad(f: dict) -> str:
        return str(f.get("short_name") or f.get("name") or "").split("/")[-1]
    havuz = [f for f in dosyalar if ad(f).lower().rsplit(".", 1)[-1] in VIDEO_UZ and not ("sample" in ad(f).lower() and "samples" not in ad(f).lower())] or list(dosyalar)
    boy = lambda f: -(f.get("size") or 0)  # noqa: E731
    if ipucu:
        for f in havuz:
            if ad(f).lower() == ipucu.lower():
                return f
    e = h.get("episode")
    if e is not None:
        s, e = int(1 if h.get("season") is None else h["season"]), int(e)
        desenler = [rf"s0*{s}[ ._-]*e0*{e}(\D|$)", rf"(\D|^)0*{s}x0*{e}(\D|$)"]
        if h.get("kitsu"):
            a = int(h["kitsu"][1] or e)
            desenler = [rf"(\se|\sep|episode|\s-|^)[ ._]*0*{a}(v\d)?(\D|$)", rf"\[0*{a}(v\d)?\]", rf"(e|ep|episode|-|\s)[ ._]*0*{a}(v\d)?(\D|$)", *desenler]
        for d in desenler:
            if isabet := sorted((f for f in havuz if re.search(d, ad(f), re.I)), key=boy):
                return isabet[0]
        if len(havuz) > 1:      # yanlış bölümün görüntüsü verilmesin
            return None
    return min(havuz, key=boy, default=None)


def _ac(cekirdek: Callable[[str, dict], object], k: dict, hedef: dict) -> str:
    """Kopyanın oynatma adresi."""
    no = cekirdek("torbox/add_magnet", {"magnet": f"magnet:?xt=urn:btih:{k['hash']}", "hash": k["hash"]})
    for _ in range(5):
        t = cekirdek("torbox/torrent", {"id": no})
        if (t.get("download_present") or t.get("download_finished")) and t.get("files"):
            break
        time.sleep(1.5)
    else:
        raise Olmadi("hazır değil")
    f = dosya_sec(t["files"], hedef, k.get("filename"))
    if not f:
        raise Olmadi("dosya yok")
    return cekirdek("torbox/stream_link", {"torrent_id": no, "file_id": f["id"]})


_bulunan: dict[tuple, dict] = {}        # (asıl kopya, bölüm, boy, kim için) → görüntüsü tutan kopya
_kilit = threading.Lock()


def kopya_bul(cekirdek: Callable[[str, dict], object], url: str, hash_: str, hedef: dict, asil: dict, ses: int, boy: int, kim: str,
              uygun: Callable[[str, dict], bool], surer: Callable[[], bool] = lambda: True) -> tuple[str, dict, tuple[int, int], dict] | None:
    """Filmin istenen boydaki, zamanı asıl kopyayla eşleşen başka kopyası:
    (adresi, bilgisi, aynı dildeki ses izleri (asılda, bunda), {"oran", "kayma"})."""
    diller = asil["diller"]
    anahtar = (hash_, hedef.get("season"), hedef.get("episode"), boy, kim)
    eski = _bulunan.get(anahtar)
    liste = [eski] if eski else adaylar(cekirdek("kaynak/bul", {"target": hedef})[0] or [], hash_, asil["sure"], boy, diller, hedef.get("title") or "")
    for k in liste:
        if not surer():
            raise Olmadi("vazgeçildi")
        try:
            u = _ac(cekirdek, k, hedef)
            kucuk = _bak_ya_da_bos(u) if izinli(u) else {"sure": 0}
            if kucuk["sure"] < 30 or not kucuk["en"] or not uygun(u, kucuk):
                continue
            izler = _ortak_iz(diller, kucuk["diller"], ses) or ((ses, 0) if kucuk["diller"] and not diller[ses] else None)
            s = izler and esle(url, izler[0], asil, u, izler[1], kucuk)
        except HTTPException:
            raise
        except Exception as e:
            log.info("goruntu adayi olmadi: %s", type(e).__name__)
            continue
        if s:
            with _kilit:
                _bulunan[anahtar] = k
                while len(_bulunan) > 2000:
                    _bulunan.pop(next(iter(_bulunan)))
            return u, kucuk, izler, s
    _bulunan.pop(anahtar, None)
    return None


def make_router(current_account: Callable[..., int], cekirdek: Callable[[str, dict], object]) -> APIRouter:
    r = APIRouter()
    havuz = ThreadPoolExecutor(4, thread_name_prefix="goruntu")
    isler: dict[str, tuple[int, Future, float]] = {}
    son_is: dict[tuple[int, str], str] = {}     # cihazın en son isteği: öncekiler yarıda bırakılır
    kilit = threading.Lock()

    def hazirla(b: GoruntuIn, acc: int, kimlik: str) -> str:
        t0 = time.time()
        sahip = (acc, "g:" + b.cihaz)
        surer = lambda: son_is.get(sahip) == kimlik  # noqa: E731
        asil = _bak_ya_da_bos(b.url)
        if asil["sure"] < 30:
            raise Olmadi("Video okunamadı")
        diller = asil["diller"]
        ses = b.ses_no if b.ses_no is not None and b.ses_no < len(diller) else next((i for i, d in enumerate(diller) if d and d in b.dil), 0 if diller else None)

        def yayin(kur: Callable[[], Oturum], ne: str) -> str:
            if not surer():
                raise Olmadi("vazgeçildi")
            # hazırlık sürerken film ilerledi; oynatıcı bulunduğu dakikadan geçecek
            anahtar = oturum_ac(sahip, b.boy, b.bas + time.time() - t0, kur)
            log.info("goruntu %dp %s %.0f sn", b.boy, ne, time.time() - t0)
            return f"/api/tv/hafif/{anahtar}/liste.m3u8"

        def kendisi() -> str:
            return yayin(lambda: Oturum(b.url, asil["sure"], ses, b.boy, (asil["en"], asil["boy"], asil["kare"])), "ayni kopya")

        yeni = asil["kod"] in ("hevc", "av1", "vp9")
        if asil["en"] <= 2000 and not (yeni and asil["en"] > 1300):
            return kendisi()
        if ses is None or not b.target.get("title"):
            raise Olmadi("Bu videonun küçüğü hazırlanamıyor")

        def uygun(_: str, k: dict) -> bool:
            return k["en"] <= 2000 and not (b.boy == 1080 and (k["en"] < 1300 or k["kod"] != "h264"))

        if x := kopya_bul(cekirdek, b.url, b.hash, b.target, asil, ses, b.boy, "", uygun, surer):
            url, kucuk, _, s = x
            return yayin(lambda: Oturum(url, asil["sure"], ses, b.boy, (kucuk["en"], kucuk["boy"], kucuk["kare"]), (b.url, 1, 0.0), (s["oran"], s["kayma"], kucuk["sure"])), "kucuk kopya")
        # küçük kopyası yok: 1080p HEVC zorlukla da olsa canlı küçültülür, 4K küçültülemez
        if asil["en"] <= 2000 and b.boy != 1080:
            return kendisi()
        raise Olmadi(f"Bu filmin {b.boy}P görüntüsü bulunamadı")

    @r.post("/api/goruntu")
    def baslat(b: GoruntuIn, acc: int = Depends(current_account)):
        if not izinli(b.url) or len(json.dumps(b.target)) > 4000:
            raise HTTPException(400, "Bu adres açılamaz")
        kimlik = secrets.token_urlsafe(16)
        with kilit:
            for k in [k for k, (_, f, t) in isler.items() if time.time() - t > 600]:
                del isler[k]
            if len(son_is) > 5000:
                son_is.clear()
            son_is[acc, "g:" + b.cihaz] = kimlik
            isler[kimlik] = (acc, havuz.submit(hazirla, b, acc, kimlik), time.time())
        return {"is": kimlik}

    @r.post("/api/goruntu/kapat")
    def kapat(b: KapatIn, acc: int = Depends(current_account)):
        sahip = (acc, "g:" + b.cihaz)
        with kilit:
            son_is.pop(sahip, None)
        oturum_kapat(sahip)
        return {"ok": True}

    @r.get("/api/goruntu/{kimlik}")
    async def durum(kimlik: str, acc: int = Depends(current_account)):
        i = isler.get(kimlik)
        if not i or i[0] != acc:
            raise HTTPException(404, "İstek bulunamadı")
        bitis = time.time() + 20
        while not i[1].done():
            if time.time() > bitis:
                return {"durum": "bekle"}
            await asyncio.sleep(0.3)
        try:
            return {"durum": "hazir", "yol": i[1].result()}
        except Olmadi as e:
            return {"durum": "olmadi", "neden": str(e)}
        except HTTPException as e:
            return {"durum": "olmadi", "neden": str(e.detail)}
        except Exception as e:
            log.warning("goruntu: %s", type(e).__name__)
            return {"durum": "olmadi", "neden": "Şu an hazırlanamadı, biraz sonra tekrar dene"}

    return r
